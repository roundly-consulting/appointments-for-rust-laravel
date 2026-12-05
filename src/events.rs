//! The package's events, with the PHP twin's names and fields. Each waits for the surrounding
//! transaction to commit (and runs at once outside one), as the PHP twin's
//! `ShouldDispatchAfterCommit` events do: a write that rolls back never announces itself.

use laravel::event::Event;
use laravel::time::Timestamp;

use crate::enums::Status;
use crate::models::{Appointment, Participant};

/// An appointment was stored: by the API or a factory (the PHP model's `created` event).
#[derive(Debug, Clone, Event)]
pub struct AppointmentCreated {
    /// The appointment.
    pub appointment: Appointment,
}

/// An appointment was saved with changes (the PHP model's `updated` event).
#[derive(Debug, Clone, Event)]
pub struct AppointmentUpdated {
    /// The appointment.
    pub appointment: Appointment,
}

/// An appointment moved to another time.
#[derive(Debug, Clone, Event)]
pub struct AppointmentRescheduled {
    /// The appointment, as saved.
    pub appointment: Appointment,
    /// Where it started before (UTC).
    pub previous_starts_at: Timestamp,
}

/// An appointment's status changed.
#[derive(Debug, Clone, Event)]
pub struct AppointmentStatusChanged {
    /// The appointment, as saved.
    pub appointment: Appointment,
    /// The status it left.
    pub from: Status,
    /// The status it has now.
    pub to: Status,
}

/// A participant row was stored.
#[derive(Debug, Clone, Event)]
pub struct ParticipantCreated {
    /// The row.
    pub participant: Participant,
}

/// A participant row was saved with changes (a removed participant coming back included).
#[derive(Debug, Clone, Event)]
pub struct ParticipantUpdated {
    /// The row.
    pub participant: Participant,
}

/// A participant was removed (its row soft-deleted).
#[derive(Debug, Clone, Event)]
pub struct ParticipantDeleted {
    /// The row.
    pub participant: Participant,
}
