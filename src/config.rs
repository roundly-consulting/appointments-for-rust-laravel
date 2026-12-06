//! The package settings (`APPOINTMENTS_*`), with the PHP twin's strict readers.

use std::future::Future;

use laravel::config::Section;
use laravel::context::Context;
use laravel::time::tz::TimeZone;
use package_toolkit_for_rust_laravel::config::{ConfigError, ensure_one_of};

tokio::task_local! {
    static SCOPED: AppointmentsConfig;
}

/// Minutes in a year: the longest default duration accepted.
pub(crate) const MAX_DURATION_MINUTES: i64 = 525_600;

/// The ceiling on the recurrence cap.
const MAX_OCCURRENCES: i64 = 100_000;

/// The package's settings, read from the environment (the PHP twin's `config/appointments.php`).
///
/// Settings the PHP twin keeps in its config file without an env variable read
/// `APPOINTMENTS_<KEY>` here. Hosts may also change them in code with
/// `config.section_mut::<AppointmentsConfig>()`, or for one piece of work with
/// [`AppointmentsConfig::scope`]. A blank value is not set, so the default applies. Every value is
/// checked when the application boots.
// One switch per PHP config key; they are independent settings, not a state machine.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Debug, Section)]
pub struct AppointmentsConfig {
    /// Run the package migrations (`APPOINTMENTS_RUN_MIGRATIONS`); off when the host copies them.
    #[env("APPOINTMENTS_RUN_MIGRATIONS", default = true)]
    pub run_migrations: bool,

    /// The key type of the participant columns (`APPOINTMENTS_KEY_TYPE`, any case, blank is
    /// `bigint`): it must name this build's type, `bigint` by default, `uuid` with the `uuid-keys`
    /// feature, `ulid` with `ulid-keys`.
    #[env("APPOINTMENTS_KEY_TYPE", default = "bigint")]
    pub key_type: String,

    /// The zone a new appointment gets when none is named, and the zone a wall-clock string is
    /// read in (`APPOINTMENTS_TIMEZONE`, an IANA name); blank: UTC.
    #[env("APPOINTMENTS_TIMEZONE", default = "")]
    pub timezone: String,

    /// Minutes an appointment lasts when it names neither an end nor a duration
    /// (`APPOINTMENTS_DEFAULT_DURATION_MINUTES`, 1–525600).
    #[env("APPOINTMENTS_DEFAULT_DURATION_MINUTES", default = "60")]
    pub default_duration_minutes: String,

    /// Refuse a booking that overlaps a participant's live appointment
    /// (`APPOINTMENTS_PREVENT_CONFLICTS`); a call may also ask for it.
    #[env("APPOINTMENTS_PREVENT_CONFLICTS", default = false)]
    pub prevent_conflicts: bool,

    /// The most occurrences one recurrence expands to (`APPOINTMENTS_RECURRENCE_MAX_OCCURRENCES`,
    /// 1–100000).
    #[env("APPOINTMENTS_RECURRENCE_MAX_OCCURRENCES", default = "365")]
    pub recurrence_max_occurrences: String,

    /// Refuse a review whose author's attendance isn't verified
    /// (`APPOINTMENTS_REVIEWS_REQUIRE_VERIFIED_ATTENDANCE`).
    #[env("APPOINTMENTS_REVIEWS_REQUIRE_VERIFIED_ATTENDANCE", default = false)]
    pub reviews_require_verified_attendance: bool,

    /// Keep the approval status sync inside the transition matrix
    /// (`APPOINTMENTS_APPROVALS_ENFORCE_TRANSITIONS`).
    #[env("APPOINTMENTS_APPROVALS_ENFORCE_TRANSITIONS", default = false)]
    pub approvals_enforce_transitions: bool,
}

fn blank(value: &str) -> bool {
    value.trim().is_empty()
}

/// A whole number from `min` to `max`, as the PHP `Config::integer()` reads it.
fn integer(key: &str, value: &str, default: i64, min: i64, max: i64) -> Result<i64, ConfigError> {
    if blank(value) {
        return Ok(default);
    }
    let trimmed = value.trim();
    let digits = trimmed.strip_prefix(['-', '+']).unwrap_or(trimmed);
    let parsed = if !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()) {
        trimmed.parse::<i64>().ok()
    } else {
        None
    };
    parsed
        .filter(|number| (min..=max).contains(number))
        .ok_or_else(|| ConfigError::invalid(key, value, format!("expected an integer from {min} to {max}")))
}

impl AppointmentsConfig {
    /// The settings in force: the [`scope`](Self::scope)d ones, else the running
    /// application's, else the defaults (a unit test, a raw Tokio task), never a panic.
    #[must_use]
    pub fn current() -> Self {
        if let Ok(scoped) = SCOPED.try_with(Clone::clone) {
            return scoped;
        }
        Context::current()
            .and_then(|_| laravel::config().get::<Self>().cloned())
            .unwrap_or_default()
    }

    /// Runs `work` with `self` as the settings, as PHP's `config()->set('appointments.…')` does
    /// for the rest of a request. Only `work` (and what it awaits in place) sees them: a queued
    /// job or a spawned task reads the application's settings.
    pub async fn scope<F: Future>(self, work: F) -> F::Output {
        SCOPED.scope(self, work).await
    }

    /// Checks every setting, as the PHP twin's strict readers do one by one.
    ///
    /// # Errors
    ///
    /// The first problem: a key type other than this build's, an unknown timezone, or a duration or
    /// cap out of range.
    pub fn validate(&self) -> Result<(), ConfigError> {
        let key_type = if blank(&self.key_type) {
            "bigint"
        } else {
            self.key_type.trim()
        };
        ensure_one_of(
            "appointments.key_type",
            &key_type.to_ascii_lowercase(),
            &[crate::support::keys::KEY_TYPE],
        )?;
        self.configured_timezone()?;
        self.default_duration()?;
        self.max_occurrences()?;
        Ok(())
    }

    /// The configured zone, canonically spelled; `None` when not set.
    ///
    /// # Errors
    ///
    /// A name that isn't an IANA time zone.
    pub fn configured_timezone(&self) -> Result<Option<String>, ConfigError> {
        if blank(&self.timezone) {
            return Ok(None);
        }
        let zone = TimeZone::get(self.timezone.trim()).map_err(|_| {
            ConfigError::invalid(
                "appointments.timezone",
                &self.timezone,
                "a timezone identifier such as Europe/Bratislava",
            )
        })?;
        Ok(Some(zone.iana_name().unwrap_or(self.timezone.trim()).to_owned()))
    }

    /// The zone an appointment gets when none is named: the configured one, else UTC (Laravel
    /// Rust has no application timezone; its clock is UTC).
    ///
    /// # Errors
    ///
    /// A configured name that isn't an IANA time zone.
    pub fn default_timezone(&self) -> Result<String, ConfigError> {
        Ok(self.configured_timezone()?.unwrap_or_else(|| "UTC".to_owned()))
    }

    /// Minutes an appointment lasts when it names neither an end nor a duration: 1 to a year.
    ///
    /// # Errors
    ///
    /// A value that isn't a whole number from 1 to 525600.
    pub fn default_duration(&self) -> Result<i64, ConfigError> {
        integer(
            "appointments.default_duration_minutes",
            &self.default_duration_minutes,
            60,
            1,
            MAX_DURATION_MINUTES,
        )
    }

    /// The most occurrences one recurrence expands to.
    ///
    /// # Errors
    ///
    /// A value that isn't a whole number from 1 to 100000.
    pub fn max_occurrences(&self) -> Result<i64, ConfigError> {
        integer(
            "appointments.recurrence.max_occurrences",
            &self.recurrence_max_occurrences,
            365,
            1,
            MAX_OCCURRENCES,
        )
    }
}
