use laravel::time::{Timestamp, ZonedDateTime};
use package_toolkit_for_rust_laravel::async_trait;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use reviews_for_rust_laravel::PendingReview;

use crate::builder::AppointmentBuilder;
use crate::data::{AppointmentData, ParticipantData, ParticipantTarget, RecurrenceRule, Reschedule};
use crate::enums::Status;
use crate::error::Result;
use crate::handle::AppointmentHandle;
use crate::models::{Appointment, Participant};

/// Everything the package offers an application (the PHP `Appointments` facade). Every write,
/// from the builder, a handle or an [`Appointment`] method, lands on one of these methods, so
/// [`AppointmentsFake`](crate::AppointmentsFake) sees it.
#[async_trait]
pub trait AppointmentsApi: Send + Sync {
    /// Starts a fluent appointment: `.starting_at(..).lasting(..).with_participant(..).create()`.
    fn schedule(&self, name: &str) -> AppointmentBuilder {
        AppointmentBuilder::new(name)
    }

    /// Creates an appointment.
    async fn create(&self, data: AppointmentData) -> Result<Appointment>;

    /// Creates a recurring series, all-or-nothing. The rule falls back to `data.recurrence`;
    /// with neither, the series is the single appointment.
    async fn create_recurring(&self, data: AppointmentData, rule: Option<RecurrenceRule>) -> Result<Vec<Appointment>>;

    /// One appointment: reschedule it, move its status, manage its participants, export it.
    fn for_appointment(&self, appointment: Appointment) -> AppointmentHandle {
        AppointmentHandle::new(appointment)
    }

    /// The participant's live appointments overlapping the window; cancelled and declined ones
    /// never conflict, and `ignore` leaves one out.
    async fn conflicts(
        &self,
        participant: &ModelRef,
        start: Timestamp,
        end: Timestamp,
        ignore: Option<&Appointment>,
    ) -> Result<Vec<Appointment>>;

    /// Whether the participant is free for the whole window.
    async fn is_available(
        &self,
        participant: &ModelRef,
        start: Timestamp,
        end: Timestamp,
        ignore: Option<&Appointment>,
    ) -> Result<bool>;

    /// One RFC 5545 calendar holding a `VEVENT` per appointment: a subscribable feed.
    async fn ics(&self, appointments: &[Appointment]) -> Result<String>;

    /// The start times `rule` expands to from `start`, capped by
    /// `APPOINTMENTS_RECURRENCE_MAX_OCCURRENCES`. Nothing is written.
    fn occurrences(&self, start: &ZonedDateTime, rule: &RecurrenceRule) -> Result<Vec<ZonedDateTime>>;

    /// Moves `appointment` (fires `AppointmentRescheduled`).
    async fn reschedule(&self, appointment: Appointment, input: Reschedule) -> Result<Appointment>;

    /// Moves `appointment`'s status (fires `AppointmentStatusChanged`; a no-op when it already
    /// has `to`).
    async fn transition(&self, appointment: Appointment, to: Status) -> Result<Appointment>;

    /// Adds a participant (fires `ParticipantCreated`, or `ParticipantUpdated` for one coming
    /// back).
    async fn add_participant(
        &self,
        appointment: &Appointment,
        data: ParticipantData,
        prevent_conflicts: bool,
    ) -> Result<Participant>;

    /// Removes a participant (fires `ParticipantDeleted`).
    async fn remove_participant(&self, appointment: &Appointment, target: ParticipantTarget) -> Result<()>;

    /// Opens a review of `appointment` by `author`, verified by the attendance resolver.
    async fn review(&self, appointment: &Appointment, author: ModelRef) -> Result<PendingReview>;

    /// Lapses expired appointment approvals: how many decisions and requests lapsed.
    async fn expire_approvals(&self) -> Result<u64>;
}
