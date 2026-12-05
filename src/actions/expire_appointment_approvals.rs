use approvals_for_rust_laravel::{Sweep, approvals};

use crate::error::Result;
use crate::models::Appointment;

/// Lapses the expired approval decisions and requests of appointments only (the PHP
/// `appointments:expire-approvals` command's body); other subjects' approvals are left alone. An
/// appointment whose request resolves as a result is cancelled by the approval sync.
#[derive(Debug, Clone, Copy, Default)]
pub struct ExpireAppointmentApprovals;

impl ExpireAppointmentApprovals {
    /// The action.
    #[must_use]
    pub fn new() -> Self {
        Self
    }

    /// How many decisions and requests lapsed.
    ///
    /// # Errors
    ///
    /// An approvals or database error.
    pub async fn execute(&self) -> Result<u64> {
        let morph = <Appointment as laravel::model::Model>::META.morph;
        Ok(approvals().await?.expire(Sweep::now().of_type(morph)).await?)
    }
}
