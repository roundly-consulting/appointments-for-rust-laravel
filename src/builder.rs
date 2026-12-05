//! The fluent booking (the PHP `AppointmentBuilder`).

use approvals_for_rust_laravel::{ApprovalRule, StageDefinition};
use contacts_for_rust_laravel::{ContactData, ContactType};
use geolocation_for_rust_laravel::Coordinates;
use laravel::time::ZonedDateTime;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::{Map, Value};

use crate::config::AppointmentsConfig;
use crate::data::{AppointmentData, ApprovalPlan, ParticipantData, RecurrenceRule, When};
use crate::enums::{ParticipantRole, Status};
use crate::error::{AppointmentsError, Result};
use crate::models::Appointment;
use crate::support::time;

/// `appointments().schedule(name)`: a fluent appointment. [`create`](Self::create) and
/// [`create_recurring`](Self::create_recurring) hand the finished [`AppointmentData`] to the
/// registered API, so a fake sees them.
///
/// A step that can't take its input (a duration under a minute, a text that isn't a date,
/// coordinates out of range) keeps the chain going and makes `create()` fail with that error:
/// the first one wins, and nothing is written.
#[derive(Debug, Clone)]
#[must_use = "a builder does nothing until `create()`"]
pub struct AppointmentBuilder {
    name: String,
    starts_at: Option<ZonedDateTime>,
    duration_minutes: Option<i64>,
    ends_at: Option<When>,
    timezone: Option<String>,
    description: Option<String>,
    meta: Option<Map<String, Value>>,
    status: Status,
    prevent_conflicts: bool,
    recurrence: Option<RecurrenceRule>,
    location: Option<String>,
    coordinates: Option<Coordinates>,
    participants: Vec<ParticipantData>,
    contacts: Vec<ContactData>,
    approval: ApprovalPlan,
    approval_requested: bool,
    error: Option<AppointmentsError>,
}

impl AppointmentBuilder {
    /// A booking named `name`; build it with `appointments().schedule(name)`.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            starts_at: None,
            duration_minutes: None,
            ends_at: None,
            timezone: None,
            description: None,
            meta: None,
            status: Status::Pending,
            prevent_conflicts: false,
            recurrence: None,
            location: None,
            coordinates: None,
            participants: Vec::new(),
            contacts: Vec::new(),
            approval: ApprovalPlan::default(),
            approval_requested: false,
            error: None,
        }
    }

    fn fail(mut self, error: AppointmentsError) -> Self {
        self.error.get_or_insert(error);
        self
    }

    /// When it starts. An instant or a zoned moment keeps its instant; text without an offset is
    /// read in the zone given earlier with [`in_timezone`](Self::in_timezone), else
    /// `APPOINTMENTS_TIMEZONE`, else UTC.
    pub fn starting_at(mut self, at: impl Into<When>) -> Self {
        match self.moment(&at.into()) {
            Ok(moment) => {
                self.starts_at = Some(moment);
                self
            }
            Err(error) => self.fail(error),
        }
    }

    /// When it starts, read in `timezone`, which is also stored on the appointment for local
    /// display (the PHP `startingAt($at, $timezone)`).
    pub fn starting_at_in(self, at: impl Into<When>, timezone: impl Into<String>) -> Self {
        self.in_timezone(timezone).starting_at(at)
    }

    /// The zone the appointment is booked in: stored on it, and the zone later text moments are
    /// read in.
    pub fn in_timezone(mut self, timezone: impl Into<String>) -> Self {
        self.timezone = Some(timezone.into());
        self
    }

    /// How long it lasts, in minutes (at least one). Replaces an earlier [`until`](Self::until).
    pub fn lasting(mut self, minutes: i64) -> Self {
        if minutes < 1 {
            return self.fail(AppointmentsError::NonPositiveDuration { minutes });
        }
        if minutes > crate::config::MAX_DURATION_MINUTES {
            return self.fail(AppointmentsError::DurationTooLong { minutes });
        }
        self.duration_minutes = Some(minutes);
        self.ends_at = None;
        self
    }

    /// When it ends: read like [`starting_at`](Self::starting_at) and measured against the start
    /// whenever that is given, before or after this call. Replaces an earlier
    /// [`lasting`](Self::lasting); `create()` fails with `EndsBeforeStart` unless the end comes
    /// after the start.
    pub fn until(mut self, at: impl Into<When>) -> Self {
        self.ends_at = Some(at.into());
        self.duration_minutes = None;
        self
    }

    /// With a description.
    pub fn described_as(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// With free-form data.
    pub fn with_meta(mut self, meta: Map<String, Value>) -> Self {
        self.meta = Some(meta);
        self
    }

    /// Starting in `status` (pending by default).
    pub fn with_status(mut self, status: Status) -> Self {
        self.status = status;
        self
    }

    /// With `participant` (any host model), in no particular role.
    pub fn with_participant(mut self, participant: impl Into<ParticipantData>) -> Self {
        self.participants.push(participant.into());
        self
    }

    /// With `participant` in `role`.
    pub fn with_participant_as(self, participant: &ModelRef, role: ParticipantRole) -> Self {
        self.with_participant(ParticipantData::new(participant.clone()).role(role))
    }

    /// The venue's coordinates, and optionally its name.
    pub fn located(mut self, latitude: f64, longitude: f64, venue: Option<&str>) -> Self {
        match Coordinates::new(latitude, longitude) {
            Ok(coordinates) => {
                self.coordinates = Some(coordinates);
                if let Some(venue) = venue {
                    self.location = Some(venue.to_owned());
                }
                self
            }
            Err(_) => self.fail(AppointmentsError::InvalidCoordinates { latitude, longitude }),
        }
    }

    /// The venue's coordinates.
    pub fn at(mut self, coordinates: Coordinates) -> Self {
        self.coordinates = Some(coordinates);
        self
    }

    /// The venue's name.
    pub fn venue(mut self, location: impl Into<String>) -> Self {
        self.location = Some(location.into());
        self
    }

    /// An email contact on the appointment (primary by default: the ICS `ORGANIZER`).
    pub fn with_contact_email(self, email: impl Into<String>, label: Option<&str>, primary: bool) -> Self {
        self.with_contact(ContactType::Email, email.into(), label, primary)
    }

    /// A phone contact on the appointment.
    pub fn with_contact_phone(self, phone: impl Into<String>, label: Option<&str>, primary: bool) -> Self {
        self.with_contact(ContactType::Phone, phone.into(), label, primary)
    }

    fn with_contact(mut self, kind: ContactType, value: String, label: Option<&str>, primary: bool) -> Self {
        let mut contact = ContactData::new(kind, value).primary(primary);
        if let Some(label) = label {
            contact = contact.label(label);
        }
        self.contacts.push(contact);
        self
    }

    /// Requires sign-off from `approvers` before the booking is confirmed: it is created pending
    /// with an approval request, and the request's resolution drives its status.
    pub fn require_approval_from(
        mut self,
        approvers: impl IntoIterator<Item = ModelRef>,
        rule: ApprovalRule,
        quorum: Option<i64>,
    ) -> Self {
        self.approval.approvers = approvers.into_iter().collect();
        self.approval.rule = rule;
        self.approval.quorum = quorum;
        self.approval_requested = true;
        self
    }

    /// How the flat approval request resolves.
    pub fn approval_rule(mut self, rule: ApprovalRule) -> Self {
        self.approval.rule = rule;
        self
    }

    /// The flat request's quorum or weighted threshold.
    pub fn approval_quorum(mut self, quorum: Option<i64>) -> Self {
        self.approval.quorum = quorum;
        self
    }

    /// Opens the approval as a staged pipeline: each stage opens once the previous one clears.
    pub fn approval_stages(mut self, stages: impl IntoIterator<Item = StageDefinition>) -> Self {
        self.approval.stages = stages.into_iter().collect();
        self.approval_requested = true;
        self
    }

    /// Whether a rejected stage rejects the request (yes by default).
    pub fn reject_on_stage_rejection(mut self, reject: bool) -> Self {
        self.approval.reject_on_stage_rejection = reject;
        self
    }

    /// Opens the approval from a named workflow preset (`APPROVALS_WORKFLOWS`), with the flat
    /// approvers or one group per stage ([`approval_stage_approvers`](Self::approval_stage_approvers)).
    pub fn approval_workflow(mut self, name: impl Into<String>) -> Self {
        self.approval.workflow = Some(name.into());
        self.approval_requested = true;
        self
    }

    /// The approver groups of a staged workflow preset, one per stage.
    pub fn approval_stage_approvers(mut self, groups: impl IntoIterator<Item = Vec<ModelRef>>) -> Self {
        self.approval.stage_approvers = groups.into_iter().collect();
        self.approval_requested |= !self.approval.stage_approvers.is_empty();
        self
    }

    /// Repeating by `rule` (for [`create_recurring`](Self::create_recurring)).
    pub fn recurring(mut self, rule: RecurrenceRule) -> Self {
        self.recurrence = Some(rule);
        self
    }

    /// Refusing a clash with a participant's other bookings.
    pub fn prevent_conflicts(mut self, prevent: bool) -> Self {
        self.prevent_conflicts = prevent;
        self
    }

    /// Creates it.
    ///
    /// # Errors
    ///
    /// The first error of the chain, `EndsBeforeStart`, or any error of
    /// [`AppointmentsApi::create`](crate::AppointmentsApi::create).
    pub async fn create(self) -> Result<Appointment> {
        let data = self.into_data()?;
        crate::helper::api().await?.create(data).await
    }

    /// One appointment per occurrence of the [`recurring`](Self::recurring) rule,
    /// all-or-nothing; without a rule, the single appointment.
    ///
    /// # Errors
    ///
    /// As [`create`](Self::create), for any occurrence.
    pub async fn create_recurring(self) -> Result<Vec<Appointment>> {
        let data = self.into_data()?;
        crate::helper::api().await?.create_recurring(data, None).await
    }

    /// The finished booking.
    ///
    /// # Errors
    ///
    /// The first error of the chain, or `EndsBeforeStart`.
    pub fn into_data(self) -> Result<AppointmentData> {
        if let Some(error) = self.error {
            return Err(error);
        }
        let starts_at = self.starts_at.clone().unwrap_or_else(laravel::now);
        let duration_minutes = self.duration_from(&starts_at)?;
        Ok(AppointmentData {
            name: self.name,
            starts_at: starts_at.timestamp(),
            duration_minutes,
            timezone: self.timezone,
            description: self.description,
            meta: self.meta,
            status: self.status,
            participants: self.participants,
            recurrence: self.recurrence,
            prevent_conflicts: self.prevent_conflicts,
            location: self.location,
            coordinates: self.coordinates,
            contacts: self.contacts,
            approval: self.approval_requested.then_some(self.approval),
            recurrence_group: None,
        })
    }

    /// The explicit duration, or the one `until()` implies against the final start, in whole
    /// minutes (truncated).
    fn duration_from(&self, starts_at: &ZonedDateTime) -> Result<Option<i64>> {
        let Some(until) = &self.ends_at else {
            return Ok(self.duration_minutes);
        };
        let ends_at = self.moment(until)?;
        if ends_at.timestamp() <= starts_at.timestamp() {
            return Err(AppointmentsError::EndsBeforeStart {
                starts_at: Box::new(starts_at.clone()),
                ends_at: Box::new(ends_at),
            });
        }
        Ok(Some(time::minutes_between(starts_at.timestamp(), ends_at.timestamp())))
    }

    /// `at` as a zoned moment, text read in the booking's zone.
    fn moment(&self, at: &When) -> Result<ZonedDateTime> {
        let zone = match (&self.timezone, at) {
            (Some(timezone), _) => timezone.clone(),
            (None, When::Text(_)) => AppointmentsConfig::current().default_timezone()?,
            (None, _) => String::new(),
        };
        at.in_zone(&zone)
    }
}
