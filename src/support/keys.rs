//! Host model keys: the type of the participant columns, chosen at build time because a model's
//! field type can't change at runtime (PHP `APPOINTMENTS_KEY_TYPE`). Integers by default; UUIDs
//! with the `uuid-keys` feature, ULIDs with `ulid-keys`.

use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};

use crate::error::AppointmentsError;

#[cfg(all(feature = "ulid-keys", feature = "uuid-keys"))]
compile_error!("enable one of the `ulid-keys` and `uuid-keys` features, not both");

/// A participant's key as the `participant_id` column stores it: an integer by default.
#[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
pub type ParticipantKey = i64;
/// A participant's key as the `participant_id` column stores it (the `ulid-keys` feature): the
/// toolkit's [`LowerUlid`](package_toolkit_for_rust_laravel::ulid::LowerUlid), bound and stored
/// lower case as PHP's `HasUlids` writes it.
#[cfg(feature = "ulid-keys")]
pub type ParticipantKey = package_toolkit_for_rust_laravel::ulid::LowerUlid;
/// A participant's key as the `participant_id` column stores it (the `uuid-keys` feature).
#[cfg(feature = "uuid-keys")]
pub type ParticipantKey = laravel::str::Uuid;

/// The participant key type this build stores, as `APPOINTMENTS_KEY_TYPE` names it.
#[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
pub const KEY_TYPE: &str = "bigint";
/// The participant key type this build stores, as `APPOINTMENTS_KEY_TYPE` names it.
#[cfg(feature = "ulid-keys")]
pub const KEY_TYPE: &str = "ulid";
/// The participant key type this build stores, as `APPOINTMENTS_KEY_TYPE` names it.
#[cfg(feature = "uuid-keys")]
pub const KEY_TYPE: &str = "uuid";

/// The key type in an error message: `integer`, `UUID` or `ULID`.
pub(crate) const KEY_NOUN: &str = if cfg!(feature = "uuid-keys") {
    "UUID"
} else if cfg!(feature = "ulid-keys") {
    "ULID"
} else {
    "integer"
};

/// `reference`'s key as this build stores it, only in its canonical spelling, so one model never
/// answers to two keys: an integer as `5` or `"5"` (never `"05"`, `"+5"` or `" 5"`); a UUID in its
/// lowercase hyphenated form; a ULID in its 26 characters, all upper or all lower case.
pub fn parse(reference: &ModelRef) -> Option<ParticipantKey> {
    parse_key(&reference.id)
}

#[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
fn parse_key(key: &RefKey) -> Option<ParticipantKey> {
    key.as_int()
}

#[cfg(feature = "uuid-keys")]
fn parse_key(key: &RefKey) -> Option<ParticipantKey> {
    match key {
        RefKey::String(id) => id.parse::<ParticipantKey>().ok().filter(|uuid| uuid.to_string() == *id),
        RefKey::Int(_) => None,
    }
}

#[cfg(feature = "ulid-keys")]
fn parse_key(key: &RefKey) -> Option<ParticipantKey> {
    match key {
        // `LowerUlid` reads either case and refuses mixed case.
        RefKey::String(id) => id.parse::<ParticipantKey>().ok(),
        RefKey::Int(_) => None,
    }
}

/// The key of `reference` as the participant columns store it.
///
/// # Errors
///
/// [`AppointmentsError::UnsupportedKey`] for a key that isn't a canonical key of this build's type.
pub(crate) fn key_of(reference: &ModelRef) -> Result<ParticipantKey, AppointmentsError> {
    parse(reference).ok_or_else(|| AppointmentsError::UnsupportedKey(reference.clone()))
}

/// `reference` with its key in the form the columns store.
///
/// # Errors
///
/// [`AppointmentsError::UnsupportedKey`] for a key that isn't a canonical key of this build's type.
pub(crate) fn normalised(reference: &ModelRef) -> Result<ModelRef, AppointmentsError> {
    Ok(ModelRef::new(reference.kind.clone(), key_of(reference)?))
}
