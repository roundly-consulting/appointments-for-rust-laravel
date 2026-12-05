//! The package's listeners: the model events mapped to the package events (factories too, as the
//! PHP models' `$dispatchesEvents`), and the approvals bridge (the PHP
//! `SyncAppointmentStatusFromApproval`).

use approvals_for_rust_laravel::events::ApprovalRequestResolved;
use laravel::event::Event;
use laravel::model::{Created, Updated};

use crate::actions::sync_status_from_approval::SyncStatusFromApproval;
use crate::error::framework;
use crate::events::{AppointmentCreated, AppointmentUpdated, ParticipantCreated, ParticipantUpdated};
use crate::models::{Appointment, Participant};

pub(crate) async fn appointment_created(event: Event<Created<Appointment>>) -> laravel::Result<()> {
    AppointmentCreated {
        appointment: event.model.clone(),
    }
    .dispatch()
    .await
}

pub(crate) async fn appointment_updated(event: Event<Updated<Appointment>>) -> laravel::Result<()> {
    AppointmentUpdated {
        appointment: event.model.clone(),
    }
    .dispatch()
    .await
}

pub(crate) async fn participant_created(event: Event<Created<Participant>>) -> laravel::Result<()> {
    ParticipantCreated {
        participant: event.model.clone(),
    }
    .dispatch()
    .await
}

pub(crate) async fn participant_updated(event: Event<Updated<Participant>>) -> laravel::Result<()> {
    ParticipantUpdated {
        participant: event.model.clone(),
    }
    .dispatch()
    .await
}

pub(crate) async fn approval_resolved(event: Event<ApprovalRequestResolved>) -> laravel::Result<()> {
    SyncStatusFromApproval.execute(&event.request).await.map_err(framework)
}
