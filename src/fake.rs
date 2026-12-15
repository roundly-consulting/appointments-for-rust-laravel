//! The recording, still-performing stand-in for the API (the PHP `Appointments::fake()`).

use std::sync::Mutex;

use laravel::time::{Timestamp, ZonedDateTime};
use package_toolkit_for_rust_laravel::async_trait;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use reviews_for_rust_laravel::PendingReview;

use crate::contract::AppointmentsApi;
use crate::data::{AppointmentData, ParticipantData, ParticipantTarget, RecurrenceRule, Reschedule};
use crate::enums::Status;
use crate::error::Result;
use crate::manager::AppointmentsManager;
use crate::models::{Appointment, Participant};

/// One write the fake saw.
// A test record: kept unboxed so a match reads like the PHP arrays.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum Recorded {
    /// An appointment was created (one per occurrence of a series).
    Scheduled(Appointment),
    /// An appointment moved.
    Rescheduled {
        /// The appointment, as saved.
        appointment: Appointment,
        /// Where it started before.
        previous: Timestamp,
    },
    /// An appointment's status moved (a no-op transition is not recorded).
    Transitioned {
        /// The appointment, as saved.
        appointment: Appointment,
        /// The status it left.
        from: Status,
        /// The status it has now.
        to: Status,
    },
    /// A participant was added through a handle.
    ParticipantAdded {
        /// The appointment.
        appointment: Appointment,
        /// The participating model.
        participant: ModelRef,
        /// Its row.
        row: Participant,
    },
    /// A participant was removed (a row removal is recorded as the model it stands for).
    ParticipantRemoved {
        /// The appointment.
        appointment: Appointment,
        /// The participating model.
        participant: ModelRef,
    },
}

/// Swap it in with `app.swap_as(fake.clone() as Arc<dyn AppointmentsApi>)`. Every operation
/// still runs against the database, so availability checks, participant reads, the host trait
/// and the package events behave normally, while each write is recorded, from wherever it came:
/// the helper, the builder, a handle or an [`Appointment`] method.
///
/// Participants listed on a new booking are part of its scheduling, not "added": only
/// `for_appointment(a).participants().add(..)` records a participant as added.
///
/// ```ignore
/// let fake = Arc::new(AppointmentsFake::default());
/// app.swap_as(fake.clone() as Arc<dyn AppointmentsApi>);
/// // … run the code under test …
/// fake.assert_scheduled(|appointment| appointment.name == "Kickoff");
/// fake.assert_nothing_rescheduled();
/// ```
#[derive(Debug, Default)]
pub struct AppointmentsFake {
    recorded: Mutex<Vec<Recorded>>,
}

impl AppointmentsFake {
    /// A fake with nothing recorded.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Every write recorded so far, in order.
    pub fn recorded(&self) -> Vec<Recorded> {
        self.recorded
            .lock()
            .map_or_else(|_| Vec::new(), |recorded| recorded.clone())
    }

    fn record(&self, entry: Recorded) {
        if let Ok(mut recorded) = self.recorded.lock() {
            recorded.push(entry);
        }
    }

    fn scheduled(&self) -> Vec<Appointment> {
        self.recorded()
            .into_iter()
            .filter_map(|entry| match entry {
                Recorded::Scheduled(appointment) => Some(appointment),
                _ => None,
            })
            .collect()
    }

    fn rescheduled(&self) -> Vec<(Appointment, Timestamp)> {
        self.recorded()
            .into_iter()
            .filter_map(|entry| match entry {
                Recorded::Rescheduled { appointment, previous } => Some((appointment, previous)),
                _ => None,
            })
            .collect()
    }

    fn transitioned(&self) -> Vec<(Appointment, Status, Status)> {
        self.recorded()
            .into_iter()
            .filter_map(|entry| match entry {
                Recorded::Transitioned { appointment, from, to } => Some((appointment, to, from)),
                _ => None,
            })
            .collect()
    }

    fn added(&self) -> Vec<(Appointment, ModelRef, Participant)> {
        self.recorded()
            .into_iter()
            .filter_map(|entry| match entry {
                Recorded::ParticipantAdded {
                    appointment,
                    participant,
                    row,
                } => Some((appointment, participant, row)),
                _ => None,
            })
            .collect()
    }

    fn removed(&self) -> Vec<(Appointment, ModelRef)> {
        self.recorded()
            .into_iter()
            .filter_map(|entry| match entry {
                Recorded::ParticipantRemoved {
                    appointment,
                    participant,
                } => Some((appointment, participant)),
                _ => None,
            })
            .collect()
    }

    /// Asserts that an appointment matching `filter` was scheduled (`|_| true`: any).
    ///
    /// # Panics
    ///
    /// When none matches.
    #[track_caller]
    pub fn assert_scheduled(&self, filter: impl Fn(&Appointment) -> bool) {
        assert!(
            self.scheduled().iter().any(filter),
            "Expected an appointment to be scheduled matching the filter, but none matched."
        );
    }

    /// Asserts that nothing was scheduled.
    ///
    /// # Panics
    ///
    /// When something was.
    #[track_caller]
    pub fn assert_nothing_scheduled(&self) {
        none(self.scheduled().len(), "no appointment to be scheduled");
    }

    /// Asserts that an appointment matching `filter` (the appointment, its previous start) was
    /// rescheduled.
    ///
    /// # Panics
    ///
    /// When none matches.
    #[track_caller]
    pub fn assert_rescheduled(&self, filter: impl Fn(&Appointment, Timestamp) -> bool) {
        assert!(
            self.rescheduled()
                .iter()
                .any(|(appointment, previous)| filter(appointment, *previous)),
            "Expected an appointment to be rescheduled matching the filter, but none matched."
        );
    }

    /// Asserts that nothing was rescheduled.
    ///
    /// # Panics
    ///
    /// When something was.
    #[track_caller]
    pub fn assert_nothing_rescheduled(&self) {
        none(self.rescheduled().len(), "no appointment to be rescheduled");
    }

    /// Asserts a status transition matching `filter` (the appointment, the target status, the
    /// previous one).
    ///
    /// # Panics
    ///
    /// When none matches.
    #[track_caller]
    pub fn assert_transitioned(&self, filter: impl Fn(&Appointment, Status, Status) -> bool) {
        assert!(
            self.transitioned()
                .iter()
                .any(|(appointment, to, from)| filter(appointment, *to, *from)),
            "Expected an appointment status transition matching the filter, but none matched."
        );
    }

    /// Asserts that no status moved.
    ///
    /// # Panics
    ///
    /// When one did.
    #[track_caller]
    pub fn assert_nothing_transitioned(&self) {
        none(self.transitioned().len(), "no appointment status transition");
    }

    /// Asserts that a participant matching `filter` (the appointment, the model, its new row) was
    /// added.
    ///
    /// # Panics
    ///
    /// When none matches.
    #[track_caller]
    pub fn assert_participant_added(&self, filter: impl Fn(&Appointment, &ModelRef, &Participant) -> bool) {
        assert!(
            self.added()
                .iter()
                .any(|(appointment, participant, row)| filter(appointment, participant, row)),
            "Expected a participant to be added matching the filter, but none matched."
        );
    }

    /// Asserts that no participant was added.
    ///
    /// # Panics
    ///
    /// When one was.
    #[track_caller]
    pub fn assert_no_participant_added(&self) {
        none(self.added().len(), "no participant to be added");
    }

    /// Asserts that a participant matching `filter` (the appointment, the model) was removed.
    ///
    /// # Panics
    ///
    /// When none matches.
    #[track_caller]
    pub fn assert_participant_removed(&self, filter: impl Fn(&Appointment, &ModelRef) -> bool) {
        assert!(
            self.removed()
                .iter()
                .any(|(appointment, participant)| filter(appointment, participant)),
            "Expected a participant to be removed matching the filter, but none matched."
        );
    }

    /// Asserts that no participant was removed.
    ///
    /// # Panics
    ///
    /// When one was.
    #[track_caller]
    pub fn assert_no_participant_removed(&self) {
        none(self.removed().len(), "no participant to be removed");
    }
}

#[track_caller]
fn none(count: usize, expectation: &str) {
    assert!(count == 0, "Expected {expectation}, but there were {count}.");
}

#[async_trait]
impl AppointmentsApi for AppointmentsFake {
    async fn create(&self, data: AppointmentData) -> Result<Appointment> {
        let appointment = AppointmentsManager.create(data).await?;
        self.record(Recorded::Scheduled(appointment.clone()));
        Ok(appointment)
    }

    async fn create_recurring(&self, data: AppointmentData, rule: Option<RecurrenceRule>) -> Result<Vec<Appointment>> {
        let series = AppointmentsManager.create_recurring(data, rule).await?;
        for appointment in &series {
            self.record(Recorded::Scheduled(appointment.clone()));
        }
        Ok(series)
    }

    async fn conflicts(
        &self,
        participant: &ModelRef,
        start: Timestamp,
        end: Timestamp,
        ignore: Option<&Appointment>,
    ) -> Result<Vec<Appointment>> {
        AppointmentsManager.conflicts(participant, start, end, ignore).await
    }

    async fn is_available(
        &self,
        participant: &ModelRef,
        start: Timestamp,
        end: Timestamp,
        ignore: Option<&Appointment>,
    ) -> Result<bool> {
        AppointmentsManager.is_available(participant, start, end, ignore).await
    }

    async fn ics(&self, appointments: &[Appointment]) -> Result<String> {
        AppointmentsManager.ics(appointments).await
    }

    fn occurrences(&self, start: &ZonedDateTime, rule: &RecurrenceRule) -> Result<Vec<ZonedDateTime>> {
        AppointmentsManager.occurrences(start, rule)
    }

    async fn reschedule(&self, appointment: Appointment, input: Reschedule) -> Result<Appointment> {
        // The real action moves the row as stored, so its start is the previous one.
        let previous = stored(&appointment)
            .await?
            .map_or(appointment.starts_at, |row| row.starts_at);
        let appointment = AppointmentsManager.reschedule(appointment, input).await?;
        self.record(Recorded::Rescheduled {
            appointment: appointment.clone(),
            previous,
        });
        Ok(appointment)
    }

    async fn transition(&self, appointment: Appointment, to: Status) -> Result<Appointment> {
        // The real action decides on the stored status, not the caller's copy.
        let from = stored(&appointment).await?.map_or(appointment.status, |row| row.status);
        let appointment = AppointmentsManager.transition(appointment, to).await?;
        // Asking for the status it already has is a no-op (no write, no event), so not a
        // transition.
        if from != to {
            self.record(Recorded::Transitioned {
                appointment: appointment.clone(),
                from,
                to,
            });
        }
        Ok(appointment)
    }

    async fn add_participant(
        &self,
        appointment: &Appointment,
        data: ParticipantData,
        prevent_conflicts: bool,
    ) -> Result<Participant> {
        let participant = data.participant.clone();
        let row = AppointmentsManager
            .add_participant(appointment, data, prevent_conflicts)
            .await?;
        self.record(Recorded::ParticipantAdded {
            appointment: appointment.clone(),
            participant,
            row: row.clone(),
        });
        Ok(row)
    }

    async fn remove_participant(&self, appointment: &Appointment, target: ParticipantTarget) -> Result<()> {
        // A participant row is recorded as the model it stands for, so one filter serves both.
        let participant = match &target {
            ParticipantTarget::Model(reference) => Some(reference.clone()),
            ParticipantTarget::Row(id) => Participant::query()
                .filter(Participant::id.eq(*id))
                .first()
                .await?
                .map(|row| row.participant()),
        };
        AppointmentsManager.remove_participant(appointment, target).await?;
        if let Some(participant) = participant {
            self.record(Recorded::ParticipantRemoved {
                appointment: appointment.clone(),
                participant,
            });
        }
        Ok(())
    }

    async fn review(&self, appointment: &Appointment, author: ModelRef) -> Result<PendingReview> {
        AppointmentsManager.review(appointment, author).await
    }

    async fn expire_approvals(&self) -> Result<u64> {
        AppointmentsManager.expire_approvals().await
    }
}

/// `appointment`'s row as stored now, if it is.
async fn stored(appointment: &Appointment) -> Result<Option<Appointment>> {
    Ok(Appointment::query()
        .filter(Appointment::id.eq(appointment.id))
        .first()
        .await?)
}
