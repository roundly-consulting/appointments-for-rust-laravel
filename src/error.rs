//! The package's one error type, with the PHP twin's exception messages (English, as the PHP
//! twin ships no language files).

use approvals_for_rust_laravel::ApprovalsError;
use contacts_for_rust_laravel::ContactsError;
use geolocation_for_rust_laravel::Coordinates;
use laravel::time::ZonedDateTime;
use package_toolkit_for_rust_laravel::config::ConfigError;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use reviews_for_rust_laravel::ReviewsError;

use crate::enums::Status;
use crate::models::Appointment;
use crate::support::time::iso8601;

fn appointment_label(appointment: Option<i64>) -> String {
    appointment.map_or_else(|| "this appointment".to_owned(), |id| format!("appointment [{id}]"))
}

fn coordinates_problem(latitude: f64, longitude: f64) -> String {
    Coordinates::new(latitude, longitude)
        .err()
        .map_or_else(|| "Invalid coordinates.".to_owned(), |error| error.to_string())
}

/// Everything the appointments API can fail with.
#[derive(Debug, Clone, thiserror::Error, laravel::errors::Status)]
#[non_exhaustive]
pub enum AppointmentsError {
    /// `InvalidScheduleException::nonPositiveDuration()`: a duration under one minute.
    #[error("An appointment must last at least one minute; {minutes} given.")]
    #[status(422)]
    NonPositiveDuration {
        /// The minutes given.
        minutes: i64,
    },

    /// `InvalidScheduleException::durationTooLong()`: a duration over a year (525600 minutes), the
    /// longest the default duration may be. An end past every calendar would otherwise collapse
    /// onto the start and block nothing.
    #[error("An appointment may last at most 525600 minutes; {minutes} given.")]
    #[status(422)]
    DurationTooLong {
        /// The minutes given.
        minutes: i64,
    },

    /// `InvalidScheduleException::endsBeforeStart()`: the end does not come after the start.
    #[error(
        "An appointment must end after it starts; it starts at {} and ends at {}.",
        iso8601(starts_at),
        iso8601(ends_at)
    )]
    #[status(422)]
    EndsBeforeStart {
        /// The start.
        starts_at: Box<ZonedDateTime>,
        /// The end.
        ends_at: Box<ZonedDateTime>,
    },

    /// `InvalidRecurrenceException::interval()`.
    #[error("A recurrence interval must be at least 1; {interval} given.")]
    #[status(422)]
    InvalidInterval {
        /// The interval given.
        interval: i64,
    },

    /// `InvalidRecurrenceException::count()`.
    #[error("A recurrence count must be at least 1; {count} given.")]
    #[status(422)]
    InvalidCount {
        /// The count given.
        count: i64,
    },

    /// `InvalidRecurrenceException::weekday()`.
    #[error("A recurrence weekday must be an ISO weekday from 1 (Monday) to 7 (Sunday); {weekday} given.")]
    #[status(422)]
    InvalidWeekday {
        /// The weekday given.
        weekday: i64,
    },

    /// `InvalidStatusTransitionException`: the lifecycle forbids the move.
    #[error("Cannot transition appointment status from \"{from}\" to \"{to}\".")]
    #[status(422)]
    InvalidTransition {
        /// The current status.
        from: Status,
        /// The status asked for.
        to: Status,
    },

    /// `DuplicateParticipantException`: the model already takes part (in the appointment, or
    /// twice in a new booking).
    #[error("[{} #{}] already takes part in {}.", participant.kind, participant.id, appointment_label(*appointment))]
    #[status(409)]
    DuplicateParticipant {
        /// The model.
        participant: ModelRef,
        /// The appointment's key; `None` for a booking not stored yet.
        appointment: Option<i64>,
    },

    /// `ParticipantNotFoundException`: it does not take part in the appointment.
    #[error("[{} #{}] does not take part in appointment [{appointment}].", participant.kind, participant.id)]
    #[status(404)]
    ParticipantNotFound {
        /// The model (or participant row) given.
        participant: ModelRef,
        /// The appointment's key.
        appointment: i64,
    },

    /// `SchedulingConflictException`: a participant is booked in an overlapping slot.
    #[error("The requested time conflicts with {} existing appointment(s).", conflicts.len())]
    #[status(409)]
    SchedulingConflict {
        /// The overlapping appointments.
        conflicts: Vec<Appointment>,
    },

    /// `CannotReviewAppointmentException`: attendance is required and not verified.
    #[error("The author did not attend appointment [{appointment}], so it cannot be reviewed.")]
    #[status(403)]
    CannotReview {
        /// The appointment's key.
        appointment: i64,
    },

    /// A text moment that isn't one of the ISO 8601 forms the builder reads (free-form English
    /// such as `next monday` has no Rust parser; pass a `ZonedDateTime` instead).
    #[error("The moment [{text}] is not an ISO 8601 date or date-time.")]
    #[status(422)]
    InvalidMoment {
        /// The text given.
        text: String,
    },

    /// A zone name that isn't an IANA time zone (PHP's `DateTimeZone` message).
    #[error("Unknown or bad timezone ({zone})")]
    #[status(422)]
    InvalidTimezone {
        /// The name given.
        zone: String,
    },

    /// Coordinates out of range (the geolocation twin's message).
    #[error("{}", coordinates_problem(*latitude, *longitude))]
    #[status(422)]
    InvalidCoordinates {
        /// The latitude given.
        latitude: f64,
        /// The longitude given.
        longitude: f64,
    },

    /// A participant model that isn't registered with
    /// [`AppointmentsServiceProvider::participant`](crate::AppointmentsServiceProvider::participant):
    /// with conflicts prevented, its row must be locked, and only a registered model can be. A
    /// host setup error, so a 500: the framework reports it and its message never reaches the
    /// client.
    #[error(
        "Participants of type [{morph}] are not registered: add AppointmentsServiceProvider::new().participant::<{morph}>() to lock their rows."
    )]
    #[status(500)]
    UnregisteredParticipant {
        /// The morph name.
        morph: String,
    },

    /// A host model reference whose key isn't an integer: the participant columns hold integer
    /// keys (`APPOINTMENTS_KEY_TYPE=bigint`).
    #[error("Only {} model keys are supported, [{}#{}] given.", crate::support::keys::KEY_NOUN, .0.kind, .0.id)]
    #[status(422)]
    UnsupportedKey(ModelRef),

    /// The approvals engine refused the booking's request (an unknown workflow, say).
    #[error(transparent)]
    #[status(422)]
    Approvals(ApprovalsError),

    /// The contacts package refused a contact (an invalid email, say).
    #[error(transparent)]
    #[status(422)]
    Contacts(ContactsError),

    /// The reviews package refused the review.
    #[error(transparent)]
    #[status(422)]
    Reviews(ReviewsError),

    /// A setting the package can't run with (the PHP `InvalidConfigurationException`).
    #[error("{0}")]
    #[status(500)]
    InvalidConfiguration(ConfigError),

    /// A framework error: the database or the container failed.
    #[error("{0}")]
    #[status(500)]
    Framework(laravel::Error),
}

impl AppointmentsError {
    /// The package error inside a framework error (one that crossed a transaction or a
    /// listener), else the framework error itself.
    #[must_use]
    pub fn lift(error: laravel::Error) -> Self {
        if let Some(own) = error.downcast_ref::<Self>() {
            return own.clone();
        }
        if let Some(approvals) = error.downcast_ref::<ApprovalsError>() {
            return Self::from(approvals.clone());
        }
        if let Some(contacts) = error.downcast_ref::<ContactsError>() {
            return Self::from(contacts.clone());
        }
        if let Some(reviews) = error.downcast_ref::<ReviewsError>() {
            return Self::from(reviews.clone());
        }
        Self::Framework(error)
    }
}

impl From<laravel::Error> for AppointmentsError {
    fn from(error: laravel::Error) -> Self {
        Self::lift(error)
    }
}

impl From<ConfigError> for AppointmentsError {
    fn from(error: ConfigError) -> Self {
        Self::InvalidConfiguration(error)
    }
}

impl From<ApprovalsError> for AppointmentsError {
    fn from(error: ApprovalsError) -> Self {
        match error {
            ApprovalsError::Framework(inner) => Self::lift(inner),
            other => Self::Approvals(other),
        }
    }
}

impl From<ContactsError> for AppointmentsError {
    fn from(error: ContactsError) -> Self {
        match error {
            ContactsError::Framework(inner) => Self::lift(inner),
            other => Self::Contacts(other),
        }
    }
}

impl From<ReviewsError> for AppointmentsError {
    fn from(error: ReviewsError) -> Self {
        match error {
            ReviewsError::Framework(inner) => Self::lift(inner),
            other => Self::Reviews(other),
        }
    }
}

/// The package error as a framework error, unwrapping a framework error it wrapped.
pub(crate) fn framework(error: AppointmentsError) -> laravel::Error {
    match error {
        AppointmentsError::Framework(inner) => inner,
        other => laravel::Error::from(other),
    }
}

/// The crate's result.
pub type Result<T, E = AppointmentsError> = std::result::Result<T, E>;
