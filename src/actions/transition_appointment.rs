use laravel::model::update;

use crate::enums::Status;
use crate::error::{AppointmentsError, Result};
use crate::events::AppointmentStatusChanged;
use crate::models::Appointment;
use crate::support::lock;

/// Moves an appointment's status along its lifecycle (the PHP `TransitionAppointmentAction`):
/// fires `AppointmentStatusChanged`; asking for the status it has is a no-op.
#[derive(Debug, Clone, Copy, Default)]
pub struct TransitionAppointment;

impl TransitionAppointment {
    /// The action.
    #[must_use]
    pub fn new() -> Self {
        Self
    }

    /// The appointment, as saved.
    ///
    /// # Errors
    ///
    /// [`AppointmentsError::InvalidTransition`] when the lifecycle forbids the move, or a
    /// database error.
    pub async fn execute(&self, appointment: Appointment, to: Status) -> Result<Appointment> {
        // Decided on the row as stored, locked: a stale copy (or a cancel committed meanwhile)
        // must not let `confirmed` overwrite a final status.
        lock::transaction(&[], async || {
            let mut stored = lock::lock_appointment(&appointment).await?;
            let from = stored.status;
            if from == to {
                return Ok(stored);
            }
            if !from.can_transition_to(to) {
                return Err(AppointmentsError::InvalidTransition { from, to });
            }
            update!(stored { status: to }).await?;
            AppointmentStatusChanged {
                appointment: stored.clone(),
                from,
                to,
            }
            .dispatch()
            .await?;
            Ok(stored)
        })
        .await
    }
}
