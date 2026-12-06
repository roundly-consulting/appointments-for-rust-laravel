use laravel::time::{Timestamp, ZonedDateTime};
use package_toolkit_for_rust_laravel::async_trait;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use reviews_for_rust_laravel::PendingReview;

use crate::actions::{
    AttachParticipant, CreateAppointment, DetachParticipant, ExpandRecurrence, ExpireAppointmentApprovals,
    FindConflicts, RenderIcs, RescheduleAppointment, ReviewAppointment, ScheduleRecurringAppointment,
    TransitionAppointment,
};
use crate::contract::AppointmentsApi;
use crate::data::{AppointmentData, ParticipantData, ParticipantTarget, RecurrenceRule, Reschedule};
use crate::enums::Status;
use crate::error::Result;
use crate::models::{Appointment, Participant};

/// The package's API: thin methods that run an action each (the PHP `AppointmentManager`).
#[derive(Debug, Clone, Copy, Default)]
pub struct AppointmentsManager;

#[async_trait]
impl AppointmentsApi for AppointmentsManager {
    async fn create(&self, data: AppointmentData) -> Result<Appointment> {
        running()?;
        CreateAppointment::new().execute(data).await
    }

    async fn create_recurring(&self, data: AppointmentData, rule: Option<RecurrenceRule>) -> Result<Vec<Appointment>> {
        running()?;
        match rule.or_else(|| data.recurrence.clone()) {
            Some(rule) => Box::pin(ScheduleRecurringAppointment::new().execute(data, &rule)).await,
            None => Ok(vec![CreateAppointment::new().execute(data).await?]),
        }
    }

    async fn conflicts(
        &self,
        participant: &ModelRef,
        start: Timestamp,
        end: Timestamp,
        ignore: Option<&Appointment>,
    ) -> Result<Vec<Appointment>> {
        running()?;
        FindConflicts::new().execute(participant, start, end, ignore).await
    }

    async fn is_available(
        &self,
        participant: &ModelRef,
        start: Timestamp,
        end: Timestamp,
        ignore: Option<&Appointment>,
    ) -> Result<bool> {
        running()?;
        Ok(FindConflicts::new()
            .execute(participant, start, end, ignore)
            .await?
            .is_empty())
    }

    async fn ics(&self, appointments: &[Appointment]) -> Result<String> {
        running()?;
        RenderIcs::new().execute(appointments).await
    }

    fn occurrences(&self, start: &ZonedDateTime, rule: &RecurrenceRule) -> Result<Vec<ZonedDateTime>> {
        ExpandRecurrence::new().execute(start, rule)
    }

    async fn reschedule(&self, appointment: Appointment, input: Reschedule) -> Result<Appointment> {
        running()?;
        RescheduleAppointment::new().execute(appointment, input).await
    }

    async fn transition(&self, appointment: Appointment, to: Status) -> Result<Appointment> {
        running()?;
        TransitionAppointment::new().execute(appointment, to).await
    }

    async fn add_participant(
        &self,
        appointment: &Appointment,
        data: ParticipantData,
        prevent_conflicts: bool,
    ) -> Result<Participant> {
        running()?;
        AttachParticipant::new()
            .execute(appointment, data, prevent_conflicts)
            .await
    }

    async fn remove_participant(&self, appointment: &Appointment, target: ParticipantTarget) -> Result<()> {
        running()?;
        DetachParticipant::new().execute(appointment, target).await
    }

    async fn review(&self, appointment: &Appointment, author: ModelRef) -> Result<PendingReview> {
        running()?;
        ReviewAppointment::new().execute(appointment, author).await
    }

    async fn expire_approvals(&self) -> Result<u64> {
        running()?;
        ExpireAppointmentApprovals::new().execute().await
    }
}

/// Every call but `occurrences` reads the database: an error, not a panic, outside a running
/// application.
fn running() -> Result<()> {
    Ok(package_toolkit_for_rust_laravel::app::ensure_running(
        "AppointmentsManager",
    )?)
}
