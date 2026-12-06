//! The inputs of the API (the PHP twin's DTOs).

use approvals_for_rust_laravel::{ApprovalRule, StageDefinition};
use contacts_for_rust_laravel::ContactData;
use geolocation_for_rust_laravel::Coordinates;
use laravel::str::Uuid;
use laravel::time::{Timestamp, ZonedDateTime};
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::{Map, Value};

use crate::enums::{Frequency, ParticipantRole, Status};
use crate::error::{AppointmentsError, Result};

/// A point in time as the builder takes it: an instant, a zoned moment, or text read like
/// `Carbon::parse($text, $zone)`.
#[derive(Debug, Clone, PartialEq)]
pub enum When {
    /// An exact instant.
    Instant(Timestamp),
    /// A moment in a zone (its instant counts).
    Zoned(ZonedDateTime),
    /// ISO 8601 text: `2026-07-01`, `2026-07-01 17:30`, `2026-07-01T17:30:15Z`,
    /// `2026-07-01 17:30+02:00`. Without an offset it is a wall clock in the appointment's zone
    /// (a DST gap moves forward; a fold takes the standard offset east of UTC and the daylight
    /// one west of it, as PHP does).
    Text(String),
}

impl When {
    /// The moment it names: an instant shown in UTC, a zoned moment as given, and text read in
    /// `timezone` (`Carbon::parse($text, $timezone)`, ISO 8601 forms only).
    ///
    /// # Errors
    ///
    /// [`AppointmentsError::InvalidTimezone`] for a zone that isn't an IANA name, or
    /// [`AppointmentsError::InvalidMoment`] for text that isn't an ISO 8601 date or date-time.
    pub fn in_zone(&self, timezone: &str) -> Result<ZonedDateTime> {
        match self {
            Self::Instant(instant) => Ok(instant.to_zoned_datetime(laravel::time::tz::TimeZone::UTC)),
            Self::Zoned(zoned) => Ok(zoned.clone()),
            Self::Text(text) => {
                let zone = crate::support::time::zone(timezone).ok_or_else(|| AppointmentsError::InvalidTimezone {
                    zone: timezone.to_owned(),
                })?;
                crate::support::time::parse(text, &zone)
                    .ok_or_else(|| AppointmentsError::InvalidMoment { text: text.clone() })
            }
        }
    }
}

impl From<Timestamp> for When {
    fn from(value: Timestamp) -> Self {
        Self::Instant(value)
    }
}

impl From<ZonedDateTime> for When {
    fn from(value: ZonedDateTime) -> Self {
        Self::Zoned(value)
    }
}

impl From<&ZonedDateTime> for When {
    fn from(value: &ZonedDateTime) -> Self {
        Self::Zoned(value.clone())
    }
}

impl From<&str> for When {
    fn from(value: &str) -> Self {
        Self::Text(value.to_owned())
    }
}

impl From<String> for When {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

/// One participant of a booking: a host model, its role and free-form data.
#[derive(Debug, Clone, PartialEq)]
pub struct ParticipantData {
    /// The model.
    pub participant: ModelRef,
    /// Its role.
    pub role: Option<ParticipantRole>,
    /// Free-form data; `None` when empty.
    pub meta: Option<Map<String, Value>>,
}

impl ParticipantData {
    /// `participant`, with no role or data.
    #[must_use]
    pub fn new(participant: ModelRef) -> Self {
        Self {
            participant,
            role: None,
            meta: None,
        }
    }

    /// With `role`.
    #[must_use]
    pub fn role(mut self, role: ParticipantRole) -> Self {
        self.role = Some(role);
        self
    }

    /// With `meta` (an empty map stores `NULL`, as PHP's `[]` does).
    #[must_use]
    pub fn meta(mut self, meta: Map<String, Value>) -> Self {
        self.meta = (!meta.is_empty()).then_some(meta);
        self
    }

    /// Whether both name the same model (type and canonical key: `5` and `"5"` are one model).
    #[must_use]
    pub fn is_same_participant_as(&self, other: &Self) -> bool {
        let key = |data: &Self| crate::support::keys::key_of(&data.participant).ok();
        self.participant.kind == other.participant.kind
            && match (key(self), key(other)) {
                (Some(left), Some(right)) => left == right,
                _ => self.participant.id == other.participant.id,
            }
    }
}

/// A recurrence rule (the PHP `RecurrenceData`): every `interval` days, weeks or months from the
/// start, or the listed ISO weekdays of every `interval`-th day, week or month; bounded by
/// `count`, `until` and `APPOINTMENTS_RECURRENCE_MAX_OCCURRENCES`.
#[derive(Debug, Clone, PartialEq)]
pub struct RecurrenceRule {
    /// How often.
    pub frequency: Frequency,
    /// Every Nth period (at least 1).
    pub interval: i64,
    /// The last moment an occurrence may start; at midnight it is a date, and that whole day
    /// counts.
    pub until: Option<ZonedDateTime>,
    /// How many occurrences at most (at least 1).
    pub count: Option<i64>,
    /// ISO weekdays (1 = Monday … 7 = Sunday) of each active period that occur.
    pub by_weekday: Vec<i64>,
}

impl RecurrenceRule {
    /// Every period, open-ended (the cap bounds it).
    #[must_use]
    pub fn new(frequency: Frequency) -> Self {
        Self {
            frequency,
            interval: 1,
            until: None,
            count: None,
            by_weekday: Vec::new(),
        }
    }

    /// Daily.
    #[must_use]
    pub fn daily() -> Self {
        Self::new(Frequency::Daily)
    }

    /// Weekly.
    #[must_use]
    pub fn weekly() -> Self {
        Self::new(Frequency::Weekly)
    }

    /// Monthly.
    #[must_use]
    pub fn monthly() -> Self {
        Self::new(Frequency::Monthly)
    }

    /// Every `interval`-th period.
    #[must_use]
    pub fn interval(mut self, interval: i64) -> Self {
        self.interval = interval;
        self
    }

    /// At most `count` occurrences.
    #[must_use]
    pub fn count(mut self, count: i64) -> Self {
        self.count = Some(count);
        self
    }

    /// No occurrence after `until`.
    #[must_use]
    pub fn until(mut self, until: ZonedDateTime) -> Self {
        self.until = Some(until);
        self
    }

    /// Only on these ISO weekdays.
    #[must_use]
    pub fn on_weekdays(mut self, weekdays: impl IntoIterator<Item = i64>) -> Self {
        self.by_weekday = weekdays.into_iter().collect();
        self
    }

    /// Checks the rule, as the PHP constructor does.
    ///
    /// # Errors
    ///
    /// [`AppointmentsError::InvalidInterval`], [`AppointmentsError::InvalidCount`] or
    /// [`AppointmentsError::InvalidWeekday`].
    pub fn validate(&self) -> Result<()> {
        if self.interval < 1 {
            return Err(AppointmentsError::InvalidInterval {
                interval: self.interval,
            });
        }
        if let Some(count) = self.count
            && count < 1
        {
            return Err(AppointmentsError::InvalidCount { count });
        }
        if let Some(weekday) = self.by_weekday.iter().find(|weekday| !(1..=7).contains(*weekday)) {
            return Err(AppointmentsError::InvalidWeekday { weekday: *weekday });
        }
        Ok(())
    }
}

/// The approval request a booking opens (the PHP `AppointmentApprovalData`): a named workflow
/// preset wins, then a staged pipeline, then the flat approvers with a rule and quorum.
#[derive(Debug, Clone, PartialEq)]
pub struct ApprovalPlan {
    /// The flat approvers.
    pub approvers: Vec<ModelRef>,
    /// How a flat request resolves.
    pub rule: ApprovalRule,
    /// Its quorum or weighted threshold.
    pub quorum: Option<i64>,
    /// The stages of a staged pipeline.
    pub stages: Vec<StageDefinition>,
    /// A workflow preset's name (`APPROVALS_WORKFLOWS`).
    pub workflow: Option<String>,
    /// The approver groups of a staged preset, one per stage.
    pub stage_approvers: Vec<Vec<ModelRef>>,
    /// Whether a rejected stage rejects the request.
    pub reject_on_stage_rejection: bool,
}

impl Default for ApprovalPlan {
    fn default() -> Self {
        Self {
            approvers: Vec::new(),
            rule: ApprovalRule::Unanimous,
            quorum: None,
            stages: Vec::new(),
            workflow: None,
            stage_approvers: Vec::new(),
            reject_on_stage_rejection: true,
        }
    }
}

/// An appointment to create (the PHP `AppointmentData`).
#[derive(Debug, Clone, PartialEq)]
pub struct AppointmentData {
    /// The name.
    pub name: String,
    /// When it starts.
    pub starts_at: Timestamp,
    /// How long, in minutes (at least 1); `None`: the configured default.
    pub duration_minutes: Option<i64>,
    /// The zone it is booked in; `None`: `APPOINTMENTS_TIMEZONE`, else UTC.
    pub timezone: Option<String>,
    /// A description.
    pub description: Option<String>,
    /// Free-form data.
    pub meta: Option<Map<String, Value>>,
    /// The status it starts in.
    pub status: Status,
    /// Who takes part.
    pub participants: Vec<ParticipantData>,
    /// A recurrence rule (for [`create_recurring`](crate::AppointmentsApi::create_recurring)).
    pub recurrence: Option<RecurrenceRule>,
    /// Refuse a clash with a participant's other bookings.
    pub prevent_conflicts: bool,
    /// The venue's name.
    pub location: Option<String>,
    /// The venue's coordinates.
    pub coordinates: Option<Coordinates>,
    /// Contacts stored on the appointment (its primary email is the ICS organizer).
    pub contacts: Vec<ContactData>,
    /// An approval request to open.
    pub approval: Option<ApprovalPlan>,
    /// The series it joins (set by `create_recurring`).
    pub recurrence_group: Option<Uuid>,
}

impl AppointmentData {
    /// `name`, starting at `starts_at`, with every other field at its default.
    #[must_use]
    pub fn new(name: impl Into<String>, starts_at: Timestamp) -> Self {
        Self {
            name: name.into(),
            starts_at,
            duration_minutes: None,
            timezone: None,
            description: None,
            meta: None,
            status: Status::Pending,
            participants: Vec::new(),
            recurrence: None,
            prevent_conflicts: false,
            location: None,
            coordinates: None,
            contacts: Vec::new(),
            approval: None,
            recurrence_group: None,
        }
    }

    /// Lasting `minutes`.
    #[must_use]
    pub fn duration_minutes(mut self, minutes: i64) -> Self {
        self.duration_minutes = Some(minutes);
        self
    }

    /// Booked in `timezone`.
    #[must_use]
    pub fn timezone(mut self, timezone: impl Into<String>) -> Self {
        self.timezone = Some(timezone.into());
        self
    }

    /// With `participant`.
    #[must_use]
    pub fn participant(mut self, participant: ParticipantData) -> Self {
        self.participants.push(participant);
        self
    }

    /// Repeating by `rule`.
    #[must_use]
    pub fn recurring(mut self, rule: RecurrenceRule) -> Self {
        self.recurrence = Some(rule);
        self
    }

    /// Refusing clashes.
    #[must_use]
    pub fn prevent_conflicts(mut self) -> Self {
        self.prevent_conflicts = true;
        self
    }

    /// The same appointment at `starts_at`, in `group`: one occurrence of a series (the rule is
    /// dropped, everything else carries over).
    #[must_use]
    pub fn for_occurrence(&self, starts_at: Timestamp, group: Option<Uuid>) -> Self {
        Self {
            starts_at,
            recurrence: None,
            recurrence_group: group.or(self.recurrence_group),
            ..self.clone()
        }
    }

    /// Checks the duration, as the PHP constructor does.
    ///
    /// # Errors
    ///
    /// [`AppointmentsError::NonPositiveDuration`], [`AppointmentsError::DurationTooLong`].
    pub fn validate(&self) -> Result<()> {
        match self.duration_minutes {
            Some(minutes) if minutes < 1 => Err(AppointmentsError::NonPositiveDuration { minutes }),
            Some(minutes) if minutes > crate::config::MAX_DURATION_MINUTES => {
                Err(AppointmentsError::DurationTooLong { minutes })
            }
            _ => Ok(()),
        }
    }
}

/// Moving an appointment: the new start, and optionally a new duration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reschedule {
    /// The new start.
    pub starts_at: Timestamp,
    /// The new duration in minutes; `None` keeps the current one.
    pub duration_minutes: Option<i64>,
    /// Refuse a clash with a participant's other bookings.
    pub prevent_conflicts: bool,
}

impl Reschedule {
    /// To `starts_at`, keeping the duration.
    #[must_use]
    pub fn to(starts_at: Timestamp) -> Self {
        Self {
            starts_at,
            duration_minutes: None,
            prevent_conflicts: false,
        }
    }

    /// Lasting `minutes` from now on.
    #[must_use]
    pub fn lasting(mut self, minutes: i64) -> Self {
        self.duration_minutes = Some(minutes);
        self
    }

    /// Refusing clashes.
    #[must_use]
    pub fn prevent_conflicts(mut self) -> Self {
        self.prevent_conflicts = true;
        self
    }
}

/// What to remove from an appointment: a participating model, or one of its participant rows.
#[derive(Debug, Clone, PartialEq)]
pub enum ParticipantTarget {
    /// The model.
    Model(ModelRef),
    /// A participant row, by key.
    Row(i64),
}

impl From<ModelRef> for ParticipantTarget {
    fn from(value: ModelRef) -> Self {
        Self::Model(value)
    }
}

impl From<&ModelRef> for ParticipantTarget {
    fn from(value: &ModelRef) -> Self {
        Self::Model(value.clone())
    }
}

impl From<&crate::models::Participant> for ParticipantTarget {
    fn from(value: &crate::models::Participant) -> Self {
        Self::Row(value.id)
    }
}

impl From<ModelRef> for ParticipantData {
    fn from(value: ModelRef) -> Self {
        Self::new(value)
    }
}

impl From<&ModelRef> for ParticipantData {
    fn from(value: &ModelRef) -> Self {
        Self::new(value.clone())
    }
}
