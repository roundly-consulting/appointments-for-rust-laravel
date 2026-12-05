use package_toolkit_for_rust_laravel::reference::ModelRef;
use reviews_for_rust_laravel::{HasReviews, PendingReview};

use crate::config::AppointmentsConfig;
use crate::error::{AppointmentsError, Result};
use crate::models::Appointment;
use crate::resolvers::resolver;

/// Opens a review of an appointment (the PHP `Appointment::review()`): stamped verified when the
/// bound [`VerifiedAttendanceResolver`](crate::VerifiedAttendanceResolver) says the author
/// attended; refused when attendance is required and not verified.
#[derive(Debug, Clone, Copy, Default)]
pub struct ReviewAppointment;

impl ReviewAppointment {
    /// The action.
    #[must_use]
    pub fn new() -> Self {
        Self
    }

    /// The pending review; finish it with `.rating(..)`, `.content(..)` and `.create()`.
    ///
    /// # Errors
    ///
    /// [`AppointmentsError::CannotReview`], or a database error.
    pub async fn execute(&self, appointment: &Appointment, author: ModelRef) -> Result<PendingReview> {
        let verified = resolver().await.verified(&author, appointment).await?;
        if !verified && AppointmentsConfig::current().reviews_require_verified_attendance {
            return Err(AppointmentsError::CannotReview {
                appointment: appointment.id,
            });
        }
        let review = appointment.add_review(author);
        Ok(if verified { review.verified() } else { review })
    }
}
