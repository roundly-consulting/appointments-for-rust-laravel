//! An appointment (the PHP twin's `Appointment` model).

use contacts_for_rust_laravel::HasContacts;
use geolocation_for_rust_laravel::{Coordinates, HasLocation};
use laravel::db::{Builder, Condition, col};
use laravel::model::{Changes, Draft, Faker, Hooks, IntoCreate, create, factory, model, update};
use laravel::numeric::Decimal;
use laravel::str::Uuid;
use laravel::time::tz::TimeZone;
use laravel::time::{SignedDuration, Timestamp, ZonedDateTime};
use package_toolkit_for_rust_laravel::reference::ModelRef;
use reviews_for_rust_laravel::{HasReviews, PendingReview};
use serde_json::Value;

use crate::config::AppointmentsConfig;
use crate::enums::Status;
use crate::error::Result;
use crate::models::Participant;
use crate::support::keys;
use crate::support::time::{minutes_between, plus_minutes, whole_second, zone};

/// An appointment: a named slot with a start (stored as UTC), a duration, a status, the zone it
/// was booked in, an optional venue, and its participants.
///
/// The package's reads skip trashed rows. Laravel Rust has no global scopes, so the generated
/// `query()`, `find()` and `all()` read the whole table, like PHP's `Appointment::withTrashed()`.
/// Start your own reads from [`Appointment::live()`] or filter by [`Appointment::kept()`].
///
/// `ends_at` and `duration_minutes` are kept in sync on every write, as the PHP twin's saving
/// hook does: an end without a duration derives it, and no end derives one from the duration
/// (or `APPOINTMENTS_DEFAULT_DURATION_MINUTES`). Instants are stored to the whole second.
#[model(table = "appointments", morph = "appointment", hooks)]
pub struct Appointment {
    /// The key.
    pub id: i64,
    /// A stored random identity (UUID v7), filled on insert; the ICS `UID` is built from it.
    #[default]
    pub uuid: Uuid,
    /// The name.
    pub name: String,
    /// A description.
    pub description: Option<String>,
    /// Where it is in its lifecycle.
    #[default]
    pub status: Status,
    /// Free-form data (a JSON object).
    pub meta: Option<Value>,
    /// The zone it was booked in (IANA name); `None` falls back to the configured default.
    pub timezone: Option<String>,
    /// The venue's name.
    pub location: Option<String>,
    /// The venue's latitude.
    pub latitude: Option<Decimal>,
    /// The venue's longitude.
    pub longitude: Option<Decimal>,
    /// When it starts (UTC).
    pub starts_at: Timestamp,
    /// When it ends (UTC).
    pub ends_at: Option<Timestamp>,
    /// How long it lasts, in minutes.
    pub duration_minutes: Option<i64>,
    /// The series it belongs to (shared by the occurrences of one recurrence).
    pub recurrence_group: Option<Uuid>,
    /// When it was created.
    pub created_at: Option<Timestamp>,
    /// When it last changed.
    pub updated_at: Option<Timestamp>,
    /// When it was trashed.
    pub deleted_at: Option<Timestamp>,
}

fn default_minutes() -> Result<i64> {
    Ok(AppointmentsConfig::current().default_duration()?)
}

impl Hooks for Appointment {
    #[allow(clippy::unused_async_trait_impl)] // The trait is async; these hooks do no I/O.
    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
        if draft.get(Self::uuid).is_none_or(Uuid::is_nil) {
            draft.set(Self::uuid, laravel::str::uuid7());
        }
        let Some(start) = draft.get(Self::starts_at).copied() else {
            return Ok(());
        };
        let start = whole_second(start);
        draft.set(Self::starts_at, start);
        let duration = draft.get(Self::duration_minutes).copied().flatten();
        if let Some(end) = draft.get(Self::ends_at).copied().flatten() {
            let end = whole_second(end);
            draft.set(Self::ends_at, Some(end));
            if duration.is_none() {
                draft.set(Self::duration_minutes, Some(minutes_between(start, end)));
            }
        } else {
            let minutes = match duration {
                Some(minutes) => minutes,
                None => default_minutes()?,
            };
            draft.set(Self::duration_minutes, Some(minutes));
            draft.set(Self::ends_at, Some(plus_minutes(start, minutes)));
        }
        Ok(())
    }

    #[allow(clippy::unused_async_trait_impl)]
    async fn updating(&mut self, _changes: &Changes<Self>) -> laravel::Result<()> {
        self.starts_at = whole_second(self.starts_at);
        if let Some(end) = self.ends_at {
            self.ends_at = Some(whole_second(end));
            if self.duration_minutes.is_none() {
                self.duration_minutes = Some(minutes_between(self.starts_at, whole_second(end)));
            }
        } else {
            let minutes = match self.duration_minutes {
                Some(minutes) => minutes,
                None => default_minutes()?,
            };
            self.duration_minutes = Some(minutes);
            self.ends_at = Some(plus_minutes(self.starts_at, minutes));
        }
        Ok(())
    }
}

impl Appointment {
    /// Live rows: `deleted_at IS NULL` (the PHP `SoftDeletes` scope).
    #[must_use]
    pub fn kept() -> Condition {
        col("appointments.deleted_at").is_null()
    }

    /// Trashed rows only (the PHP `onlyTrashed()`).
    #[must_use]
    pub fn only_trashed() -> Condition {
        col("appointments.deleted_at").is_not_null()
    }

    /// A query over the live appointments (the PHP `Appointment::query()`).
    pub fn live() -> Builder<Self> {
        Self::query().filter(Self::kept())
    }

    /// Starting now or later (the PHP `upcoming` scope).
    #[must_use]
    pub fn upcoming() -> Condition {
        Self::starts_at.ge(laravel::now().timestamp())
    }

    /// Started before now (the PHP `past` scope).
    #[must_use]
    pub fn past() -> Condition {
        Self::starts_at.lt(laravel::now().timestamp())
    }

    /// Starting from `from` to `to`, both included (the PHP `between` scope).
    #[must_use]
    pub fn between(from: Timestamp, to: Timestamp) -> Condition {
        Self::starts_at.ge(from) & Self::starts_at.le(to)
    }

    /// Overlapping the window from `start` to `end`; touching ranges don't overlap (the PHP
    /// `overlapping` scope).
    #[must_use]
    pub fn overlapping(start: Timestamp, end: Timestamp) -> Condition {
        Self::starts_at.lt(end) & (Self::ends_at.gt(Some(start)) | Self::ends_at.is_null())
    }

    /// In one of `statuses` (the PHP `withStatus` scope).
    #[must_use]
    pub fn with_status(statuses: impl IntoIterator<Item = Status>) -> Condition {
        Self::status.is_in(statuses.into_iter().collect::<Vec<_>>())
    }

    /// The appointments `participant` takes part in, as a live participant row (the PHP
    /// `forParticipant` scope). A key that isn't an integer matches nothing.
    #[must_use]
    pub fn for_participant(participant: &ModelRef) -> Condition {
        let Ok(id) = keys::key_of(participant) else {
            return laravel::db::any(Vec::<Condition>::new());
        };
        let rows = laravel::db::table("appointment_participants")
            .select(["appointment_id"])
            .filter(
                col("participant_type").eq(participant.kind.clone())
                    & col("participant_id").eq(id)
                    & col("deleted_at").is_null(),
            );
        col("appointments.id").is_in(rows)
    }

    /// This appointment as a host-model reference (`{type: "appointment", id}`).
    #[must_use]
    pub fn model_ref(&self) -> ModelRef {
        ModelRef::new(<Self as laravel::model::Model>::META.morph, self.id)
    }

    /// Whether it is trashed.
    #[must_use]
    pub fn trashed(&self) -> bool {
        self.deleted_at.is_some()
    }

    /// Its live participant rows, oldest first.
    pub fn participants(&self) -> Builder<Participant> {
        Participant::query()
            .filter(Participant::appointment_id.eq(self.id) & Participant::kept())
            .order_by(Participant::id.asc())
    }

    /// How long it lasts.
    #[must_use]
    pub fn duration(&self) -> SignedDuration {
        SignedDuration::from_mins(self.duration_in_minutes())
    }

    /// How long it lasts, in minutes: the stored duration, else the stored range, else the
    /// configured default.
    #[must_use]
    pub fn duration_in_minutes(&self) -> i64 {
        if let Some(minutes) = self.duration_minutes {
            return minutes;
        }
        if let Some(end) = self.ends_at {
            return minutes_between(self.starts_at, end);
        }
        default_minutes().unwrap_or(60)
    }

    /// The end: the stored one, else the start plus the duration.
    #[must_use]
    pub fn end(&self) -> Timestamp {
        self.ends_at
            .unwrap_or_else(|| plus_minutes(self.starts_at, self.duration_in_minutes()))
    }

    /// Its own zone; a row stored without one (a factory, a hand insert) falls back to
    /// `APPOINTMENTS_TIMEZONE`, then UTC.
    #[must_use]
    pub fn resolve_timezone(&self) -> String {
        match self.timezone.as_deref() {
            Some(timezone) if !timezone.is_empty() => timezone.to_owned(),
            _ => AppointmentsConfig::current()
                .default_timezone()
                .unwrap_or_else(|_| "UTC".to_owned()),
        }
    }

    fn local_zone(&self) -> TimeZone {
        zone(&self.resolve_timezone()).unwrap_or(TimeZone::UTC)
    }

    /// The start in its zone.
    #[must_use]
    pub fn starts_at_local(&self) -> ZonedDateTime {
        self.starts_at.to_zoned_datetime(self.local_zone())
    }

    /// The end in its zone.
    #[must_use]
    pub fn ends_at_local(&self) -> Option<ZonedDateTime> {
        self.ends_at.map(|end| end.to_zoned_datetime(self.local_zone()))
    }

    /// Confirms it (in place). Goes through [`appointments()`](crate::appointments), so a fake
    /// sees it.
    ///
    /// # Errors
    ///
    /// [`AppointmentsError::InvalidTransition`](crate::AppointmentsError::InvalidTransition) when the lifecycle forbids it.
    pub async fn confirm(&mut self) -> Result<()> {
        self.transition_to(Status::Confirmed).await
    }

    /// Cancels it (in place).
    ///
    /// # Errors
    ///
    /// [`AppointmentsError::InvalidTransition`](crate::AppointmentsError::InvalidTransition) when the lifecycle forbids it.
    pub async fn cancel(&mut self) -> Result<()> {
        self.transition_to(Status::Cancelled).await
    }

    /// Completes it (in place).
    ///
    /// # Errors
    ///
    /// [`AppointmentsError::InvalidTransition`](crate::AppointmentsError::InvalidTransition) when the lifecycle forbids it.
    pub async fn complete(&mut self) -> Result<()> {
        self.transition_to(Status::Completed).await
    }

    /// Declines it (in place).
    ///
    /// # Errors
    ///
    /// [`AppointmentsError::InvalidTransition`](crate::AppointmentsError::InvalidTransition) when the lifecycle forbids it.
    pub async fn decline(&mut self) -> Result<()> {
        self.transition_to(Status::Declined).await
    }

    /// Marks it a no-show (in place).
    ///
    /// # Errors
    ///
    /// [`AppointmentsError::InvalidTransition`](crate::AppointmentsError::InvalidTransition) when the lifecycle forbids it.
    pub async fn mark_no_show(&mut self) -> Result<()> {
        self.transition_to(Status::NoShow).await
    }

    /// Moves its status to `status` (in place); a no-op when it already has it.
    ///
    /// # Errors
    ///
    /// [`AppointmentsError::InvalidTransition`](crate::AppointmentsError::InvalidTransition) when the lifecycle forbids it.
    pub async fn transition_to(&mut self, status: Status) -> Result<()> {
        let api = crate::helper::api().await?;
        *self = api.transition(self.clone(), status).await?;
        Ok(())
    }

    /// It as a one-event RFC 5545 calendar.
    ///
    /// # Errors
    ///
    /// A database error (reading its contacts and participants).
    pub async fn to_ics(&self) -> Result<String> {
        crate::helper::api().await?.ics(std::slice::from_ref(self)).await
    }

    /// The great-circle distance in kilometres from its venue to `point`; `None` without
    /// coordinates.
    #[must_use]
    pub fn distance_from(&self, point: &Coordinates) -> Option<f64> {
        let coordinates = self.coordinates().ok().flatten()?;
        Some(coordinates.distance_to(point) / 1000.0)
    }

    /// Opens a review of it by `author`, stamped verified when the bound
    /// [`VerifiedAttendanceResolver`](crate::VerifiedAttendanceResolver) says the author attended.
    ///
    /// # Errors
    ///
    /// [`AppointmentsError::CannotReview`](crate::AppointmentsError::CannotReview) when attendance is required
    /// (`APPOINTMENTS_REVIEWS_REQUIRE_VERIFIED_ATTENDANCE`) and not verified.
    pub async fn review(&self, author: ModelRef) -> Result<PendingReview> {
        crate::helper::api().await?.review(self, author).await
    }

    /// Trashes it (the PHP soft `delete()`): no `AppointmentUpdated`, as PHP's soft delete is a
    /// plain query update.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn trash(&mut self) -> Result<()> {
        update!(self {
            deleted_at: Some(whole_second(laravel::now().timestamp()))
        })
        .quietly()
        .await?;
        Ok(())
    }

    /// Restores it (fires `AppointmentUpdated`, as PHP's `restore()` saves the model).
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn restore(&mut self) -> Result<()> {
        update!(self {
            deleted_at: None::<Timestamp>
        })
        .await?;
        Ok(())
    }
}

impl HasLocation for Appointment {
    fn latitude(&self) -> Option<f64> {
        self.latitude.as_ref().and_then(Decimal::to_f64)
    }

    fn longitude(&self) -> Option<f64> {
        self.longitude.as_ref().and_then(Decimal::to_f64)
    }
}

impl HasContacts for Appointment {}

impl HasReviews for Appointment {}

impl approvals_for_rust_laravel::HasApprovals for Appointment {}

impl approvals_for_rust_laravel::RequiresApproval for Appointment {}

/// Builds appointments: pending, starting tomorrow (to the second), for an hour.
#[factory(Appointment)]
pub struct AppointmentFactory;

impl AppointmentFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Appointment> {
        let tomorrow = laravel::now()
            .timestamp()
            .checked_add(SignedDuration::from_hours(24))
            .unwrap_or_else(|_| laravel::now().timestamp());
        create!(Appointment {
            name: fake.words(3),
            description: Some(fake.sentence()),
            status: Status::Pending,
            starts_at: whole_second(tomorrow),
            duration_minutes: Some(60),
        })
    }

    /// With `status`.
    #[must_use]
    pub fn with_status(self, status: Status) -> Self {
        self.state(move |appointment, _| appointment.status(status))
    }
}
