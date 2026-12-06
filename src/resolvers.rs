//! Whether a review author attended the appointment (the PHP `VerifiedAttendanceResolver`s).

use std::sync::Arc;

use package_toolkit_for_rust_laravel::async_trait;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::enums::Status;
use crate::error::Result;
use crate::models::{Appointment, Participant};
use crate::support::keys;

/// Decides whether a review's author attended the appointment, so the review is stamped
/// verified. The provider binds [`DatabaseVerifiedAttendanceResolver`]; bind your own (or
/// [`NullVerifiedAttendanceResolver`]) in `with_services` as `Arc<dyn VerifiedAttendanceResolver>`.
#[async_trait]
pub trait VerifiedAttendanceResolver: Send + Sync {
    /// Whether `author` attended `appointment`.
    async fn verified(&self, author: &ModelRef, appointment: &Appointment) -> Result<bool>;
}

/// Verified when the author takes part in the appointment and it has completed.
#[derive(Debug, Clone, Copy, Default)]
pub struct DatabaseVerifiedAttendanceResolver;

#[async_trait]
impl VerifiedAttendanceResolver for DatabaseVerifiedAttendanceResolver {
    async fn verified(&self, author: &ModelRef, appointment: &Appointment) -> Result<bool> {
        if appointment.status != Status::Completed {
            return Ok(false);
        }
        let Ok(author) = keys::normalised(author) else {
            return Ok(false);
        };
        Ok(Participant::query()
            .filter(Participant::appointment_id.eq(appointment.id) & Participant::kept() & Participant::of(&author))
            .exists()
            .await?)
    }
}

/// Never verifies: every review stays unverified.
#[derive(Debug, Clone, Copy, Default)]
pub struct NullVerifiedAttendanceResolver;

#[async_trait]
impl VerifiedAttendanceResolver for NullVerifiedAttendanceResolver {
    async fn verified(&self, _author: &ModelRef, _appointment: &Appointment) -> Result<bool> {
        Ok(false)
    }
}

/// The bound resolver, or the database one when none is bound.
pub(crate) async fn resolver() -> Arc<dyn VerifiedAttendanceResolver> {
    match package_toolkit_for_rust_laravel::app::resolve::<dyn VerifiedAttendanceResolver>().await {
        Ok(resolver) => resolver.into(),
        Err(_) => Arc::new(DatabaseVerifiedAttendanceResolver),
    }
}
