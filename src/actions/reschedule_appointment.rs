use laravel::model::update;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::actions::FindConflicts;
use crate::data::Reschedule;
use crate::error::{AppointmentsError, Result};
use crate::events::AppointmentRescheduled;
use crate::models::Appointment;
use crate::support::hosts::{Presence, registry};
use crate::support::{lock, time};

/// Moves an appointment (the PHP `RescheduleAppointmentAction`), keeping its duration unless a
/// new one is given; fires `AppointmentRescheduled`. With conflicts prevented, the appointment's
/// row and then every participant's are locked before the clash check, in the same transaction
/// as the move, so a concurrent booking or a participant joining meanwhile can't slip in.
#[derive(Debug, Clone, Copy, Default)]
pub struct RescheduleAppointment;

impl RescheduleAppointment {
    /// The action.
    #[must_use]
    pub fn new() -> Self {
        Self
    }

    /// The appointment, as saved.
    ///
    /// # Errors
    ///
    /// `NonPositiveDuration`, `DurationTooLong` (a new duration over 525600 minutes), `SchedulingConflict`, `UnregisteredParticipant`, or a database
    /// error.
    pub async fn execute(&self, appointment: Appointment, input: Reschedule) -> Result<Appointment> {
        let starts_at = time::whole_second(input.starts_at);
        if let Some(minutes) = input.duration_minutes
            && minutes > crate::config::MAX_DURATION_MINUTES
        {
            return Err(AppointmentsError::DurationTooLong { minutes });
        }
        let prevent = lock::preventing(input.prevent_conflicts);
        // The participants are read before the transaction and locked first thing in it, ahead of
        // any plain read: on MySQL's repeatable read the first plain read fixes the snapshot, so a
        // conflict check whose snapshot predates the wait for a lock would miss the booking that
        // held it. Someone who joined in between restarts the move with the new list (the last
        // attempt locks the newcomer late rather than give up).
        let mut candidates = if prevent {
            participants_of(&appointment).await?
        } else {
            Vec::new()
        };
        let conflicts = FindConflicts::new();
        let mut attempt = 1;
        loop {
            let last = attempt == ATTEMPTS;
            let outcome = lock::transaction(&candidates, async || {
                // The move is decided on the row as stored, locked: a stale copy would take its
                // previous start and kept duration from an old version, and `update!` would only
                // write what differs from it.
                let mut appointment = lock::lock_appointment(&appointment).await?;
                let previous = appointment.starts_at;
                let minutes = input
                    .duration_minutes
                    .unwrap_or_else(|| appointment.duration_in_minutes());
                if minutes < 1 {
                    return Err(AppointmentsError::NonPositiveDuration { minutes });
                }
                let ends_at = time::plus_minutes(starts_at, minutes);
                if prevent {
                    lock::lock_participants(&candidates).await?;
                    let participants = participants_of(&appointment).await?;
                    let joined: Vec<ModelRef> = participants
                        .iter()
                        .filter(|participant| !candidates.contains(participant))
                        .cloned()
                        .collect();
                    if !joined.is_empty() {
                        if !last {
                            return Ok(Outcome::Joined(participants));
                        }
                        lock::lock_participants(&joined).await?;
                    }
                    for participant in &participants {
                        let found = conflicts
                            .execute(participant, starts_at, ends_at, Some(&appointment))
                            .await?;
                        if !found.is_empty() {
                            return Err(AppointmentsError::SchedulingConflict { conflicts: found });
                        }
                    }
                }
                update!(appointment {
                    starts_at: starts_at,
                    duration_minutes: Some(minutes),
                    ends_at: Some(ends_at),
                })
                .await?;
                AppointmentRescheduled {
                    appointment: appointment.clone(),
                    previous_starts_at: previous,
                }
                .dispatch()
                .await?;
                Ok(Outcome::Moved(Box::new(appointment)))
            })
            .await?;
            match outcome {
                Outcome::Moved(appointment) => return Ok(*appointment),
                Outcome::Joined(participants) => {
                    candidates = participants;
                    attempt += 1;
                }
            }
        }
    }
}

/// How many times a move restarts for a participant who joined while it was being prepared.
const ATTEMPTS: u32 = 3;

/// One attempt's result: the move, or the participants to lock on the next attempt.
enum Outcome {
    Moved(Box<Appointment>),
    Joined(Vec<ModelRef>),
}

/// The models taking part, queried rather than trusted from the caller: one that joined after
/// the appointment was loaded must not be double-booked. A registered model whose row is gone
/// is left out, as PHP's `morphTo` finds nothing for it.
async fn participants_of(appointment: &Appointment) -> Result<Vec<ModelRef>> {
    let models = registry().await;
    let mut participants = Vec::new();
    for row in appointment.participants().get().await? {
        let participant = row.participant();
        if models.display(&participant).await? != Presence::Gone {
            participants.push(participant);
        }
    }
    Ok(participants)
}
