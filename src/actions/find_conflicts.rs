use laravel::time::Timestamp;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::enums::Status;
use crate::error::Result;
use crate::models::Appointment;
use crate::support::keys;

/// The participant's live appointments overlapping a window (the PHP `ConflictDetector`).
/// Cancelled and declined bookings never conflict, and `ignore` leaves one appointment out (the
/// one being moved).
#[derive(Debug, Clone, Copy, Default)]
pub struct FindConflicts;

impl FindConflicts {
    /// The action.
    #[must_use]
    pub fn new() -> Self {
        Self
    }

    /// The overlapping appointments, by key.
    ///
    /// # Errors
    ///
    /// `UnsupportedKey` for a participant key that isn't an integer, or a database error.
    pub async fn execute(
        &self,
        participant: &ModelRef,
        start: Timestamp,
        end: Timestamp,
        ignore: Option<&Appointment>,
    ) -> Result<Vec<Appointment>> {
        let participant = keys::normalised(participant)?;
        let mut condition = Appointment::for_participant(&participant)
            & Appointment::overlapping(start, end)
            & Appointment::status.is_not_in([Status::Cancelled, Status::Declined]);
        if let Some(ignore) = ignore.filter(|ignore| ignore.id > 0) {
            condition &= Appointment::id.ne(ignore.id);
        }
        Ok(Appointment::live()
            .filter(condition)
            .order_by(Appointment::id.asc())
            .get()
            .await?)
    }
}
