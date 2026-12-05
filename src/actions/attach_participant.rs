use laravel::model::{create, update};
use laravel::time::Timestamp;
use serde_json::Value;

use crate::actions::FindConflicts;
use crate::data::ParticipantData;
use crate::error::{AppointmentsError, Result};
use crate::models::{Appointment, Participant};
use crate::support::{keys, lock};

/// Adds a participant to an appointment (the PHP `AttachParticipantAction`). A participant
/// removed earlier is restored with the new role and data (`ParticipantUpdated`); a new one is
/// inserted (`ParticipantCreated`). With conflicts prevented, the appointment's row and the
/// model's row are locked before the clash check, in the same transaction as the write.
#[derive(Debug, Clone, Copy, Default)]
pub struct AttachParticipant;

impl AttachParticipant {
    /// The action.
    #[must_use]
    pub fn new() -> Self {
        Self
    }

    /// The participant row.
    ///
    /// # Errors
    ///
    /// `DuplicateParticipant` when the model already takes part, `SchedulingConflict` when
    /// conflicts are prevented and it is booked elsewhere in the window,
    /// `UnregisteredParticipant`, `UnsupportedKey`, or a database error.
    pub async fn execute(
        &self,
        appointment: &Appointment,
        data: ParticipantData,
        prevent_conflicts: bool,
    ) -> Result<Participant> {
        let participant = keys::normalised(&data.participant)?;
        let prevent = lock::preventing(prevent_conflicts);
        let conflicts = FindConflicts::new();
        lock::transaction(std::slice::from_ref(&participant), async || {
            // The window as stored now: a reschedule may have moved it since it was loaded.
            let window = if prevent {
                lock::lock_appointment(appointment).await?
            } else {
                appointment.clone()
            };
            if prevent {
                lock::lock_participants(std::slice::from_ref(&participant)).await?;
            }
            // Trashed rows included: the pair is unique, so a participant removed earlier comes
            // back by restoring its row, not by a second insert.
            let existing = Participant::query()
                .filter(Participant::appointment_id.eq(appointment.id) & Participant::of(&participant))
                .first()
                .await?;
            if existing.as_ref().is_some_and(|row| !row.trashed()) {
                return Err(AppointmentsError::DuplicateParticipant {
                    participant: participant.clone(),
                    appointment: Some(appointment.id),
                });
            }
            if prevent {
                let found = conflicts
                    .execute(&participant, window.starts_at, window.end(), Some(&window))
                    .await?;
                if !found.is_empty() {
                    return Err(AppointmentsError::SchedulingConflict { conflicts: found });
                }
            }
            let meta = data.meta.clone().map(Value::Object);
            if let Some(mut row) = existing {
                update!(row {
                    role: data.role,
                    meta: meta,
                    deleted_at: None::<Timestamp>,
                })
                .await?;
                return Ok(row);
            }
            let inserted = create!(Participant {
                appointment_id: appointment.id,
                participant_type: participant.kind.clone(),
                participant_id: keys::key_of(&participant)?,
                role: data.role,
                meta: meta,
            })
            .await;
            match inserted {
                Ok(row) => Ok(row),
                // A concurrent add of the same model won the unique index.
                Err(error) if laravel::db::is_unique_violation(&error) => {
                    Err(AppointmentsError::DuplicateParticipant {
                        participant: participant.clone(),
                        appointment: Some(appointment.id),
                    })
                }
                Err(error) => Err(error.into()),
            }
        })
        .await
    }
}
