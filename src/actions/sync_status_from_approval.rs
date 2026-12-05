use approvals_for_rust_laravel::models::Approval;
use approvals_for_rust_laravel::{ApprovalRequest, ApprovalStatus};
use laravel::model::update;
use serde_json::{Map, Value, json};

use crate::config::AppointmentsConfig;
use crate::enums::Status;
use crate::error::Result;
use crate::events::AppointmentStatusChanged;
use crate::models::Appointment;
use crate::support::lock;

/// Mirrors an appointment's approval-request resolution onto its status (the PHP
/// `SyncAppointmentStatusFromApproval` listener): approved confirms, rejected declines, cancelled
/// or expired cancels. A final status is never left; with
/// `APPOINTMENTS_APPROVALS_ENFORCE_TRANSITIONS` the move must also be in the transition matrix.
/// The deciding actor is stamped in `meta.approval_decided_by` as `{type, id}`.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct SyncStatusFromApproval;

impl SyncStatusFromApproval {
    pub(crate) async fn execute(self, request: &ApprovalRequest) -> Result<()> {
        let morph = <Appointment as laravel::model::Model>::META.morph;
        let (Some(kind), Some(id)) = (request.subject_type.as_deref(), request.subject_id) else {
            return Ok(());
        };
        if kind != morph {
            return Ok(());
        }
        let Some(target) = map(request.status) else {
            return Ok(());
        };
        lock::transaction(&[], async || apply(id, target, request).await).await
    }
}

/// Moves the appointment keyed `id` to `target`, decided on its row as stored and locked: a
/// cancel committed meanwhile must not be overwritten by a later decision.
async fn apply(id: i64, target: Status, request: &ApprovalRequest) -> Result<()> {
    let Some(mut appointment) = Appointment::live()
        .filter(Appointment::id.eq(id))
        .lock_for_update()
        .first()
        .await?
    else {
        return Ok(());
    };
    let from = appointment.status;
    // A final status is never left, not even when not enforcing: a decision on a request
    // still open must not bring a cancelled booking back to life.
    if from == target || from.is_final() {
        return Ok(());
    }
    if AppointmentsConfig::current().approvals_enforce_transitions && !from.can_transition_to(target) {
        return Ok(());
    }
    let meta = stamped(appointment.meta.clone(), request).await?;
    update!(appointment {
        status: target,
        meta: meta,
    })
    .await?;
    AppointmentStatusChanged {
        appointment,
        from,
        to: target,
    }
    .dispatch()
    .await?;
    Ok(())
}

const fn map(status: ApprovalStatus) -> Option<Status> {
    match status {
        ApprovalStatus::Approved => Some(Status::Confirmed),
        ApprovalStatus::Rejected => Some(Status::Declined),
        ApprovalStatus::Cancelled | ApprovalStatus::Expired => Some(Status::Cancelled),
        ApprovalStatus::Pending => None,
    }
}

/// `meta` with the latest approving or rejecting actor stamped in, when there is one.
async fn stamped(meta: Option<Value>, request: &ApprovalRequest) -> Result<Option<Value>> {
    let decision = request
        .decisions()
        .filter(Approval::status.is_in([ApprovalStatus::Approved, ApprovalStatus::Rejected]))
        .order_by(Approval::id.desc())
        .first()
        .await?;
    let Some(decision) = decision else {
        return Ok(meta);
    };
    let mut map = match meta {
        Some(Value::Object(map)) => map,
        _ => Map::new(),
    };
    map.insert(
        "approval_decided_by".to_owned(),
        json!({"type": decision.actor_type, "id": decision.actor_id}),
    );
    Ok(Some(Value::Object(map)))
}
