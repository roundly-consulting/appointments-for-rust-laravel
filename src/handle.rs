//! One booking (the PHP `AppointmentHandle` and `AppointmentParticipants`). Every write goes
//! through the registered API, so a fake sees it.

use laravel::time::Timestamp;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::{Map, Value};

use crate::data::{ParticipantData, ParticipantTarget, Reschedule};
use crate::enums::{ParticipantRole, Status};
use crate::error::Result;
use crate::models::{Appointment, Participant};
use crate::support::keys;

/// `appointments().for_appointment(appointment)`: reschedule it, move its status, manage its
/// participants, export it.
#[derive(Debug, Clone)]
pub struct AppointmentHandle {
    appointment: Appointment,
}

impl AppointmentHandle {
    /// The handle of `appointment`.
    #[must_use]
    pub fn new(appointment: Appointment) -> Self {
        Self { appointment }
    }

    /// The appointment it holds.
    #[must_use]
    pub fn appointment(&self) -> &Appointment {
        &self.appointment
    }

    /// Moves it to `starts_at`, keeping its duration (fires `AppointmentRescheduled`).
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn reschedule(&self, starts_at: Timestamp) -> Result<Appointment> {
        self.reschedule_with(Reschedule::to(starts_at)).await
    }

    /// Moves it as `input` says: a new duration, conflict prevention.
    ///
    /// # Errors
    ///
    /// `NonPositiveDuration`, `SchedulingConflict` when conflicts are prevented (here or by
    /// `APPOINTMENTS_PREVENT_CONFLICTS`) and a participant is booked, or a database error.
    pub async fn reschedule_with(&self, input: Reschedule) -> Result<Appointment> {
        crate::helper::api()
            .await?
            .reschedule(self.appointment.clone(), input)
            .await
    }

    /// Moves its status (fires `AppointmentStatusChanged`; a no-op when it already has `to`).
    ///
    /// # Errors
    ///
    /// `InvalidTransition` when the lifecycle forbids the move, or a database error.
    pub async fn transition(&self, to: Status) -> Result<Appointment> {
        crate::helper::api()
            .await?
            .transition(self.appointment.clone(), to)
            .await
    }

    /// Confirms it.
    ///
    /// # Errors
    ///
    /// As [`transition`](Self::transition).
    pub async fn confirm(&self) -> Result<Appointment> {
        self.transition(Status::Confirmed).await
    }

    /// Cancels it.
    ///
    /// # Errors
    ///
    /// As [`transition`](Self::transition).
    pub async fn cancel(&self) -> Result<Appointment> {
        self.transition(Status::Cancelled).await
    }

    /// Completes it.
    ///
    /// # Errors
    ///
    /// As [`transition`](Self::transition).
    pub async fn complete(&self) -> Result<Appointment> {
        self.transition(Status::Completed).await
    }

    /// Declines it.
    ///
    /// # Errors
    ///
    /// As [`transition`](Self::transition).
    pub async fn decline(&self) -> Result<Appointment> {
        self.transition(Status::Declined).await
    }

    /// Marks it a no-show.
    ///
    /// # Errors
    ///
    /// As [`transition`](Self::transition).
    pub async fn mark_no_show(&self) -> Result<Appointment> {
        self.transition(Status::NoShow).await
    }

    /// Adds, removes and lists who takes part.
    #[must_use]
    pub fn participants(&self) -> AppointmentParticipants {
        AppointmentParticipants {
            appointment: self.appointment.clone(),
        }
    }

    /// It as a one-event RFC 5545 calendar.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn ics(&self) -> Result<String> {
        crate::helper::api()
            .await?
            .ics(std::slice::from_ref(&self.appointment))
            .await
    }
}

/// `appointments().for_appointment(a).participants()`: who takes part in one booking.
#[derive(Debug, Clone)]
pub struct AppointmentParticipants {
    appointment: Appointment,
}

impl AppointmentParticipants {
    /// Adds `participant` (fires `ParticipantCreated`, or `ParticipantUpdated` for one removed
    /// earlier coming back).
    ///
    /// # Errors
    ///
    /// `DuplicateParticipant` when it already takes part, or a database error.
    pub async fn add(&self, participant: impl Into<ParticipantData>) -> Result<Participant> {
        self.add_with(participant.into(), false).await
    }

    /// Adds `participant` in `role` with `meta` (an empty map stores none).
    ///
    /// # Errors
    ///
    /// As [`add`](Self::add).
    pub async fn add_as(
        &self,
        participant: &ModelRef,
        role: Option<ParticipantRole>,
        meta: Map<String, Value>,
    ) -> Result<Participant> {
        let mut data = ParticipantData::new(participant.clone()).meta(meta);
        data.role = role;
        self.add_with(data, false).await
    }

    /// Adds a participant, refusing a clash with its other bookings when `prevent_conflicts`
    /// (or `APPOINTMENTS_PREVENT_CONFLICTS`).
    ///
    /// # Errors
    ///
    /// `DuplicateParticipant`, `SchedulingConflict`, `UnregisteredParticipant`, or a database
    /// error.
    pub async fn add_with(&self, data: ParticipantData, prevent_conflicts: bool) -> Result<Participant> {
        crate::helper::api()
            .await?
            .add_participant(&self.appointment, data, prevent_conflicts)
            .await
    }

    /// Removes a participant: the participating model, or one of this appointment's participant
    /// rows (fires `ParticipantDeleted`).
    ///
    /// # Errors
    ///
    /// `ParticipantNotFound` when it doesn't take part in this appointment, or a database error.
    pub async fn remove(&self, target: impl Into<ParticipantTarget>) -> Result<()> {
        crate::helper::api()
            .await?
            .remove_participant(&self.appointment, target.into())
            .await
    }

    /// Whether the model (or participant row) takes part in this appointment.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn has(&self, target: impl Into<ParticipantTarget>) -> Result<bool> {
        let condition = match target.into() {
            ParticipantTarget::Row(id) => Participant::id.eq(id),
            ParticipantTarget::Model(reference) => match keys::normalised(&reference) {
                Ok(reference) => Participant::of(&reference),
                Err(_) => return Ok(false),
            },
        };
        Ok(self.appointment.participants().filter(condition).exists().await?)
    }

    /// The live participant rows (role and meta included), oldest first; each row's
    /// [`participant()`](Participant::participant) names its model.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn all(&self) -> Result<Vec<Participant>> {
        Ok(self.appointment.participants().get().await?)
    }
}
