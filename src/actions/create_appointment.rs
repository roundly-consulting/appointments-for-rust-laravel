use approvals_for_rust_laravel::{OpenRequest, OpenStagedRequest, OpenWorkflowRequest, approvals};
use contacts_for_rust_laravel::HasContacts;
use laravel::model::create;
use laravel::numeric::Decimal;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::Value;

use crate::actions::FindConflicts;
use crate::config::AppointmentsConfig;
use crate::data::{AppointmentData, ApprovalPlan, ParticipantData};
use crate::error::{AppointmentsError, Result};
use crate::models::{Appointment, Participant};
use crate::support::{keys, lock, time};

/// Creates an appointment (the PHP `CreateAppointmentAction`): the row, its participants,
/// contacts and approval request in one transaction, so a refused or failed booking (a conflict,
/// an invalid contact, an unknown approval workflow) leaves no row and fires no event.
///
/// The start is stored as UTC to the second; the end is the start plus the duration (or
/// `APPOINTMENTS_DEFAULT_DURATION_MINUTES`); the zone is the one given, else the configured
/// default. With conflicts prevented, each participant's row is locked before the clash check.
#[derive(Debug, Clone, Copy, Default)]
pub struct CreateAppointment;

impl CreateAppointment {
    /// The action.
    #[must_use]
    pub fn new() -> Self {
        Self
    }

    /// The stored appointment.
    ///
    /// # Errors
    ///
    /// `NonPositiveDuration`, `DuplicateParticipant` (a model listed twice),
    /// `SchedulingConflict`, `UnregisteredParticipant`, `InvalidTimezone`, `UnsupportedKey`, a
    /// contacts or approvals error, or a database error.
    pub async fn execute(&self, data: AppointmentData) -> Result<Appointment> {
        data.validate()?;
        let config = AppointmentsConfig::current();
        let starts_at = time::whole_second(data.starts_at);
        let minutes = match data.duration_minutes {
            Some(minutes) => minutes,
            None => config.default_duration()?,
        };
        let ends_at = time::plus_minutes(starts_at, minutes);
        guard_against_duplicates(&data.participants)?;
        let participants: Vec<ModelRef> = data
            .participants
            .iter()
            .map(|participant| keys::normalised(&participant.participant))
            .collect::<Result<_>>()?;
        let timezone = match &data.timezone {
            Some(timezone) => {
                time::zone(timezone).ok_or_else(|| AppointmentsError::InvalidTimezone { zone: timezone.clone() })?;
                timezone.clone()
            }
            None => config.default_timezone()?,
        };
        let prevent = lock::preventing(data.prevent_conflicts);
        let conflicts = FindConflicts::new();
        lock::transaction(&participants, async || {
            if prevent {
                lock::lock_participants(&participants).await?;
                for participant in &participants {
                    let found = conflicts.execute(participant, starts_at, ends_at, None).await?;
                    if !found.is_empty() {
                        return Err(AppointmentsError::SchedulingConflict { conflicts: found });
                    }
                }
            }
            let (latitude, longitude) = match data.coordinates {
                Some(coordinates) => (decimal(coordinates.latitude()), decimal(coordinates.longitude())),
                None => (None, None),
            };
            let appointment = create!(Appointment {
                name: data.name.clone(),
                description: data.description.clone(),
                status: data.status,
                meta: data.meta.clone().map(Value::Object),
                timezone: Some(timezone.clone()),
                location: data.location.clone(),
                latitude: latitude,
                longitude: longitude,
                starts_at: starts_at,
                ends_at: Some(ends_at),
                duration_minutes: data.duration_minutes,
                recurrence_group: data.recurrence_group,
            })
            .await?;
            for (participant, reference) in data.participants.iter().zip(&participants) {
                create!(Participant {
                    appointment_id: appointment.id,
                    participant_type: reference.kind.clone(),
                    participant_id: keys::key_of(reference)?,
                    role: participant.role,
                    meta: participant.meta.clone().map(Value::Object),
                })
                .await?;
            }
            for contact in &data.contacts {
                appointment.add_contact(contact.clone()).await?;
            }
            if let Some(approval) = &data.approval {
                open_approval_request(&appointment, approval).await?;
            }
            Ok(appointment)
        })
        .await
    }
}

/// A coordinate as the `decimal(10,7)` column takes it: the shortest decimal that reads back as
/// the same float (PHP's float-to-string).
fn decimal(value: f64) -> Option<Decimal> {
    value.to_string().parse().ok()
}

fn guard_against_duplicates(participants: &[ParticipantData]) -> Result<()> {
    for (index, participant) in participants.iter().enumerate() {
        if participants
            .iter()
            .skip(index + 1)
            .any(|other| participant.is_same_participant_as(other))
        {
            return Err(AppointmentsError::DuplicateParticipant {
                participant: keys::normalised(&participant.participant)?,
                appointment: None,
            });
        }
    }
    Ok(())
}

/// Opens the booking's approval request: a named workflow preset first, then a staged pipeline,
/// then the flat approvers (none: no request).
async fn open_approval_request(appointment: &Appointment, approval: &ApprovalPlan) -> Result<()> {
    let subject = appointment.model_ref();
    let api = approvals().await?;
    if let Some(workflow) = &approval.workflow {
        let mut input = OpenWorkflowRequest::new(subject, workflow.clone());
        if approval.stage_approvers.is_empty() {
            for approver in &approval.approvers {
                input = input.approver(approver.clone());
            }
        } else {
            for group in &approval.stage_approvers {
                input = input.group(group.iter().cloned());
            }
        }
        api.open_workflow_request(input).await?;
        return Ok(());
    }
    if !approval.stages.is_empty() {
        let mut input = OpenStagedRequest::new(subject, approval.stages.iter().cloned());
        if !approval.reject_on_stage_rejection {
            input = input.continue_on_rejection();
        }
        api.open_staged_request(input).await?;
        return Ok(());
    }
    if approval.approvers.is_empty() {
        return Ok(());
    }
    api.open_request(
        OpenRequest::new(subject)
            .from(approval.approvers.iter().cloned())
            .rule(approval.rule, approval.quorum),
    )
    .await?;
    Ok(())
}
