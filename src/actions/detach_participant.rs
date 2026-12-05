use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::data::ParticipantTarget;
use crate::error::{AppointmentsError, Result};
use crate::models::{Appointment, Participant};
use crate::support::keys;

/// Removes a participant from an appointment (the PHP `DetachParticipantAction`): by the
/// participating model, or by one of the appointment's own participant rows. Rows are
/// soft-deleted one by one, each firing `ParticipantDeleted`.
#[derive(Debug, Clone, Copy, Default)]
pub struct DetachParticipant;

impl DetachParticipant {
    /// The action.
    #[must_use]
    pub fn new() -> Self {
        Self
    }

    /// Removes it.
    ///
    /// # Errors
    ///
    /// [`AppointmentsError::ParticipantNotFound`] when it doesn't take part in this appointment
    /// (a row of another appointment included), `UnsupportedKey`, or a database error.
    pub async fn execute(&self, appointment: &Appointment, target: ParticipantTarget) -> Result<()> {
        let (condition, reference) = match target {
            ParticipantTarget::Row(id) => (
                Participant::id.eq(id),
                ModelRef::new(<Participant as laravel::model::Model>::META.morph, id),
            ),
            ParticipantTarget::Model(reference) => {
                let reference = keys::normalised(&reference)?;
                (Participant::of(&reference), reference)
            }
        };
        let rows = Participant::query()
            .filter(Participant::appointment_id.eq(appointment.id) & Participant::kept() & condition)
            .order_by(Participant::id.asc())
            .get()
            .await?;
        if rows.is_empty() {
            return Err(AppointmentsError::ParticipantNotFound {
                participant: reference,
                appointment: appointment.id,
            });
        }
        for mut row in rows {
            row.trash().await?;
        }
        Ok(())
    }
}
