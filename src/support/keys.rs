//! Host model keys: the participant columns are integers (`APPOINTMENTS_KEY_TYPE=bigint`).

use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};

use crate::error::AppointmentsError;

/// The integer key of `reference`: a string spelling an integer (`"05"`, `"+5"`, `" 5"`) reads as
/// that integer, as PHP's loose key comparison does.
///
/// # Errors
///
/// [`AppointmentsError::UnsupportedKey`] for a key that isn't an integer.
pub(crate) fn key_of(reference: &ModelRef) -> Result<i64, AppointmentsError> {
    match &reference.id {
        RefKey::Int(id) => Ok(*id),
        RefKey::String(id) => id
            .trim()
            .parse::<i64>()
            .map_err(|_| AppointmentsError::UnsupportedKey(reference.clone())),
    }
}

/// `reference` with its key normalised to the integer the columns store.
///
/// # Errors
///
/// [`AppointmentsError::UnsupportedKey`] for a key that isn't an integer.
pub(crate) fn normalised(reference: &ModelRef) -> Result<ModelRef, AppointmentsError> {
    Ok(ModelRef::new(reference.kind.clone(), key_of(reference)?))
}
