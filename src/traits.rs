//! The trait host models (users, rooms, …) implement to take part in appointments.

use laravel::db::Builder;
use laravel::model::Model;
use package_toolkit_for_rust_laravel::database::SoftDeletable;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::models::{Appointment, Participant};
use crate::support::keys::ParticipantKey;

/// A host model that takes part in appointments (the PHP `HasAppointments` trait). Register it
/// with [`AppointmentsServiceProvider::participant`](crate::AppointmentsServiceProvider::participant)
/// so a booking that prevents conflicts can lock its row, and the ICS export can name it. Its key
/// is the build's [`ParticipantKey`](crate::keys::ParticipantKey): `i64`, or a UUID / ULID with
/// the `uuid-keys` / `ulid-keys` feature.
///
/// [`SoftDeletable`] says whether the model is soft-deleted (PHP `SoftDeletes`): a trashed
/// participant is gone, as PHP's `morphTo` finds nothing for it. The ICS export leaves it out and a
/// reschedule no longer checks its other bookings; the booking lock still takes its row.
///
/// ```ignore
/// impl SoftDeletable for User {
///     const DELETED_AT: Option<&'static str> = Some("deleted_at");
/// }
///
/// impl HasAppointments for User {
///     fn appointment_display_name(&self) -> Option<String> {
///         Some(self.name.clone())
///     }
/// }
///
/// let upcoming = user.appointments().filter(Appointment::upcoming()).get().await?;
/// ```
pub trait HasAppointments: Model<Key = ParticipantKey> + SoftDeletable + Send + Sync + 'static {
    /// The `CN` its ICS `ATTENDEE` line carries (the PHP twin reads the model's `name`); `None`
    /// or empty leaves it out.
    fn appointment_display_name(&self) -> Option<String> {
        None
    }

    /// Its live participant rows, oldest first.
    fn appointment_participations(&self) -> Builder<Participant> {
        let me = ModelRef::new(Self::META.morph, *Self::META.key.get(self));
        Participant::query()
            .filter(Participant::of(&me) & Participant::kept())
            .order_by(Participant::id.asc())
    }

    /// The live appointments it takes part in.
    fn appointments(&self) -> Builder<Appointment> {
        let me = ModelRef::new(Self::META.morph, *Self::META.key.get(self));
        Appointment::live().filter(Appointment::for_participant(&me))
    }
}
