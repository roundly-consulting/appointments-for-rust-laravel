//! The package's models, each with its factory.

mod appointment;
mod participant;

pub use appointment::{Appointment, AppointmentFactory};
pub use participant::{Participant, ParticipantFactory};
