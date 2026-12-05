use laravel::model::update;

use crate::enums::Status;
use crate::error::{AppointmentsError, Result};
use crate::events::AppointmentStatusChanged;
use crate::models::Appointment;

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
        let from = appointment.status;
        if from == to {
            return Ok(appointment);
        }
        if !from.can_transition_to(to) {
            return Err(AppointmentsError::InvalidTransition { from, to });
        }
        let mut appointment = appointment;
        update!(appointment { status: to }).await?;
        AppointmentStatusChanged {
            appointment: appointment.clone(),
            from,
            to,
        }
        .dispatch()
        .await?;
        Ok(appointment)
    }
}
