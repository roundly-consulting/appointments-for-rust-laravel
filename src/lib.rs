//! Appointments for Laravel Rust: a booking builder, per-appointment time zones (stored as UTC),
//! recurrence that keeps the local wall clock across DST, conflict prevention under row locks,
//! polymorphic participants, an RFC 5545 export, booking approvals and verified-attendance
//! reviews. The twin of the PHP package `appointments-for-laravel`.
//!
//! The public API comes in three layers that run the same code:
//!
//! - [`appointments()`]: the facade stand-in, resolving the [`AppointmentsApi`] contract
//!   from the container (a test can swap in [`AppointmentsFake`]);
//! - [`AppointmentsManager`]: the contract's implementation, for dependency injection;
//! - [`actions`]: the use cases themselves.
//!
//! Register [`AppointmentsServiceProvider`] (with the participant models whose rows a booking
//! locks) next to the providers of the packages it builds on:
//!
//! ```ignore
//! Application::configure().with_providers(|providers| {
//!     providers.add(MediaLibraryServiceProvider::default().model::<Review>());
//!     providers.add(ReviewsServiceProvider::new());
//!     providers.add(ContactsServiceProvider);
//!     providers.add(ApprovalsServiceProvider::new());
//!     providers.add(AppointmentsServiceProvider::new().participant::<User>());
//! });
//! ```

pub mod actions;
mod builder;
mod commands;
mod config;
mod contract;
pub mod data;
mod enums;
mod error;
pub mod events;
mod fake;
mod handle;
mod helper;
mod listeners;
pub mod models;
mod provider;
mod resolvers;
mod support;
mod traits;

pub use builder::AppointmentBuilder;
pub use config::AppointmentsConfig;
pub use contract::AppointmentsApi;
pub use data::{AppointmentData, ApprovalPlan, ParticipantData, ParticipantTarget, RecurrenceRule, Reschedule, When};
pub use enums::{Frequency, ParticipantRole, Status};
pub use error::{AppointmentsError, Result};
pub use fake::{AppointmentsFake, Recorded};
pub use handle::{AppointmentHandle, AppointmentParticipants};
pub use helper::appointments;
pub use manager::AppointmentsManager;
pub use models::{Appointment, AppointmentFactory, Participant, ParticipantFactory};
pub use provider::AppointmentsServiceProvider;
pub use resolvers::{DatabaseVerifiedAttendanceResolver, NullVerifiedAttendanceResolver, VerifiedAttendanceResolver};
pub use traits::HasAppointments;

// Hosts pass host models (`ModelRef`), implement `VerifiedAttendanceResolver` (`async_trait`) and
// read the enums' labels and options (`Helpers`) without adding the toolkit or the enums crate.
pub use enums_for_rust_laravel::Helpers;
pub use package_toolkit_for_rust_laravel::async_trait;
/// The host-model soft-delete hook every [`HasAppointments`] participant implements
/// (`impl SoftDeletable for User {}`).
pub use package_toolkit_for_rust_laravel::database::SoftDeletable;
pub use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};

/// Participant keys: the type of the `participant_id` column this build stores (`i64`; a UUID or
/// ULID with the `uuid-keys` / `ulid-keys` feature) and its canonical reading.
pub mod keys {
    pub use crate::support::keys::{KEY_TYPE, ParticipantKey, parse};
}

mod manager;
