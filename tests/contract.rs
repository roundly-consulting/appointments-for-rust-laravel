//! The PHP twin's contract fixtures, byte for byte: the schema, recurrence expansions (DST gaps
//! and folds included), the scheduling rules (text moments, stored rows, the status matrix, every
//! error message, an events + approval-sync scenario) and ICS documents.

// Host models with integer keys: the `uuid-keys` / `ulid-keys` builds run tests/participant_keys.rs.
#![cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))]

mod common;

use std::sync::atomic::{AtomicBool, Ordering};

use appointments_for_rust_laravel::events::{
    AppointmentCreated, AppointmentRescheduled, AppointmentStatusChanged, AppointmentUpdated, ParticipantCreated,
    ParticipantDeleted, ParticipantUpdated,
};
use appointments_for_rust_laravel::{
    Appointment, AppointmentData, AppointmentsConfig, Frequency, ParticipantData, ParticipantRole, RecurrenceRule,
    Reschedule, Status, When, appointments,
};
use approvals_for_rust_laravel::{ApprovalRule, Approve, Reject, approvals};
use common::{DIR, php_json, push, r, stamp, user, utc};
use contacts_for_rust_laravel::{ContactData, HasContacts};
use laravel::event::Event;
use laravel::foundation::ApplicationBuilder;
use laravel::model::create;
use laravel::numeric::Decimal;
use laravel::testing::prelude::*;
use laravel::time::ZonedDateTime;
use laravel::time::tz::TimeZone;
use serde_json::{Map, Value, json};

static RECORDING: AtomicBool = AtomicBool::new(false);

fn record(value: Value) {
    if RECORDING.load(Ordering::SeqCst) {
        push(value);
    }
}

/// `Y-m-d\TH:i:sP zone`, as the PHP fixture writes a zoned moment.
fn zoned(moment: &ZonedDateTime) -> String {
    let zone = moment.time_zone().iana_name().unwrap_or("UTC").to_owned();
    format!("{} {zone}", local(moment))
}

/// `Y-m-d\TH:i:sP`.
fn local(moment: &ZonedDateTime) -> String {
    moment.strftime("%Y-%m-%dT%H:%M:%S%:z").to_string()
}

/// Reads back a moment written by [`zoned`].
fn unzoned(text: &str) -> ZonedDateTime {
    let (instant, zone) = text.split_once(' ').expect("a zoned moment");
    let instant: laravel::time::Timestamp = instant.parse().expect("an instant");
    instant.to_zoned_datetime(TimeZone::get(zone).expect("a zone"))
}

fn create() -> Application {
    common::configure().create()
}

fn recording(builder: ApplicationBuilder) -> ApplicationBuilder {
    builder.with_events(|events, _config| {
        events.listen(async |e: Event<AppointmentCreated>| {
            record(json!({"event": "AppointmentCreated", "appointment": e.appointment.id, "status": e.appointment.status}));
            Ok::<(), laravel::Error>(())
        });
        events.listen(async |e: Event<AppointmentUpdated>| {
            record(json!({"event": "AppointmentUpdated", "appointment": e.appointment.id, "status": e.appointment.status}));
            Ok::<(), laravel::Error>(())
        });
        events.listen(async |e: Event<AppointmentStatusChanged>| {
            record(json!({"event": "AppointmentStatusChanged", "appointment": e.appointment.id, "from": e.from, "to": e.to}));
            Ok::<(), laravel::Error>(())
        });
        events.listen(async |e: Event<AppointmentRescheduled>| {
            record(json!({
                "event": "AppointmentRescheduled",
                "appointment": e.appointment.id,
                "previous_starts_at": stamp(e.previous_starts_at),
                "starts_at": stamp(e.appointment.starts_at),
            }));
            Ok::<(), laravel::Error>(())
        });
        macro_rules! participant {
            ($event:ty, $name:literal) => {
                events.listen(async |e: Event<$event>| {
                    record(json!({
                        "event": $name,
                        "appointment": e.participant.appointment_id,
                        "participant": format!("{}#{}", e.participant.participant_type, e.participant.participant_id),
                        "role": e.participant.role,
                        "trashed": e.participant.trashed(),
                    }));
                    Ok::<(), laravel::Error>(())
                });
            };
        }
        participant!(ParticipantCreated, "ParticipantCreated");
        participant!(ParticipantUpdated, "ParticipantUpdated");
        participant!(ParticipantDeleted, "ParticipantDeleted");
    })
}

fn create_recording() -> Application {
    recording(common::configure()).create()
}

fn create_with_app_url() -> Application {
    common::configure_with(common::provider(), &[("APP_URL", "https://bookings.example.test/app")]).create()
}

fn create_without_app_url() -> Application {
    // PHP's `config()->set('app.url', '')`: an empty env value falls back to the framework's
    // default, so the setting is cleared in code.
    common::configure()
        .with_config(|config, _| config.app.url = String::new())
        .create()
}

#[laravel::test(app = create)]
async fn the_schema_matches_the_php_twin(_app: Application) -> laravel::Result<()> {
    if !common::on_sqlite() {
        return Ok(());
    }
    testing_for_rust_laravel::schema::assert_matches_golden(
        DIR,
        "contract/schema.sqlite.json",
        &["appointments", "appointment_participants"],
    )
    .await
}

#[test]
fn recurrence_expands_like_the_php_twin() {
    let golden = testing_for_rust_laravel::goldens::json(DIR, "contract/recurrence.json");
    let mut results = Vec::new();
    for case in golden.as_array().expect("cases") {
        let start = unzoned(case["start"].as_str().expect("start"));
        let frequency = match case["frequency"].as_str().expect("frequency") {
            "daily" => Frequency::Daily,
            "weekly" => Frequency::Weekly,
            _ => Frequency::Monthly,
        };
        let mut rule = RecurrenceRule::new(frequency).interval(case["interval"].as_i64().expect("interval"));
        if let Some(count) = case["count"].as_i64() {
            rule = rule.count(count);
        }
        if let Some(until) = case["until"].as_str() {
            rule = rule.until(unzoned(until));
        }
        rule = rule.on_weekdays(
            case["weekdays"]
                .as_array()
                .expect("weekdays")
                .iter()
                .filter_map(Value::as_i64),
        );
        let max = case["max_occurrences"].as_i64().expect("max");
        let mut config = AppointmentsConfig::current();
        config.recurrence_max_occurrences = max.to_string();
        let occurrences = appointments_for_rust_laravel::actions::ExpandRecurrence::with_config(config)
            .execute(&start, &rule)
            .expect("expands");
        results.push(json!({
            "name": case["name"],
            "start": zoned(&start),
            "frequency": case["frequency"],
            "interval": rule.interval,
            "count": rule.count,
            "until": rule.until.as_ref().map(zoned),
            "weekdays": rule.by_weekday,
            "max_occurrences": max,
            "occurrences": occurrences.iter().map(zoned).collect::<Vec<_>>(),
        }));
    }
    testing_for_rust_laravel::goldens::assert_bytes_match(
        DIR,
        "contract/recurrence.json",
        php_json(&Value::Array(results)).as_bytes(),
    );
}

async fn row(appointment: &Appointment) -> laravel::Result<Value> {
    let fresh = Appointment::query()
        .filter(Appointment::id.eq(appointment.id))
        .first_or_fail()
        .await?;
    Ok(json!({
        "name": fresh.name,
        "status": fresh.status,
        "timezone": fresh.timezone,
        "starts_at": stamp(fresh.starts_at),
        "ends_at": fresh.ends_at.map(stamp),
        "duration_minutes": fresh.duration_minutes,
        "starts_at_local": local(&fresh.starts_at_local()),
    }))
}

fn message<T: std::fmt::Debug>(result: Result<T, appointments_for_rust_laravel::AppointmentsError>) -> String {
    result.expect_err("expected an error").to_string()
}

// One scenario, step for step as the PHP fixture test records it.
#[allow(clippy::too_many_lines)]
#[laravel::test(app = create_recording)]
async fn scheduling_follows_the_php_twin(app: Application) -> laravel::Result<()> {
    if !common::on_sqlite() {
        return Ok(());
    }
    app.travel_to(utc("2026-06-15 10:00:00"));
    let api = appointments().await?;

    // Text moments, read like the builder reads them.
    let golden = testing_for_rust_laravel::goldens::json(DIR, "contract/scheduling.json");
    let mut moments = Vec::new();
    for moment in golden["moments"].as_array().expect("moments") {
        let (text, zone) = (
            moment["text"].as_str().expect("text"),
            moment["zone"].as_str().expect("zone"),
        );
        let parsed = When::from(text).in_zone(zone).map_err(laravel::Error::from)?;
        moments.push(json!({
            "text": text,
            "zone": zone,
            "utc": parsed.timestamp().strftime("%Y-%m-%dT%H:%M:%SZ").to_string(),
            "offset": parsed.strftime("%:z").to_string(),
        }));
    }

    // Bookings through the builder: the rows as stored.
    let tokyo = utc("2026-07-01 03:00").to_zoned_datetime(TimeZone::get("Asia/Tokyo").expect("zone"));
    let mut bookings = vec![
        row(&api
            .schedule("Zoned")
            .starting_at_in("2026-07-01 17:30", "Europe/Bratislava")
            .lasting(60)
            .create()
            .await?)
        .await?,
        row(&api.schedule("Now").create().await?).await?,
        row(&api.schedule("Instant").starting_at(tokyo).create().await?).await?,
        row(&api
            .schedule("Across the fold")
            .starting_at_in("2026-10-25 01:30", "Europe/Bratislava")
            .until("2026-10-25 03:30")
            .create()
            .await?)
        .await?,
        row(&api
            .schedule("Across the gap")
            .starting_at_in("2026-03-29 01:30", "Europe/Bratislava")
            .until("2026-03-29 03:30")
            .create()
            .await?)
        .await?,
        row(&api
            .schedule("Confirmed")
            .starting_at("2026-07-01 09:00")
            .lasting(15)
            .with_status(Status::Confirmed)
            .create()
            .await?)
        .await?,
    ];
    let mut zoned_config = AppointmentsConfig::current();
    zoned_config.timezone = "Europe/Bratislava".to_owned();
    let configured = zoned_config
        .clone()
        .scope(async {
            let configured = api
                .schedule("Configured zone")
                .starting_at("2026-07-01 17:30")
                .until("2026-07-01 18:15:59")
                .create()
                .await?;
            let reversed = api
                .schedule("Until before start")
                .until("2026-07-01 18:00")
                .starting_at("2026-07-01 17:00")
                .create()
                .await?;
            Ok::<_, appointments_for_rust_laravel::AppointmentsError>([configured, reversed])
        })
        .await?;
    for appointment in &configured {
        bookings.push(row(appointment).await?);
    }
    let mut longer = zoned_config;
    longer.default_duration_minutes = "90".to_owned();
    let default = longer
        .scope(async {
            api.schedule("Default duration")
                .starting_at("2026-07-01 08:00")
                .create()
                .await
        })
        .await?;
    bookings.push(row(&default).await?);

    // The status lifecycle.
    let mut statuses = Map::new();
    for status in Status::ALL {
        statuses.insert(
            status.as_str().to_owned(),
            json!({"color": status.color(), "final": status.is_final(), "transitions": status.transitions()}),
        );
    }

    // Every error message.
    let ada = user("Ada").await?;
    let bob = user("Bob").await?;
    let booked = api
        .schedule("Booked")
        .starting_at("2026-08-01 10:00")
        .with_participant(r(&ada))
        .create()
        .await?;
    let relative = |message: String| {
        message
            .replace(&format!("[{}]", booked.id), "[:appointment]")
            .replace(&format!("user #{}]", ada.id), "user #:ada]")
            .replace(&format!("user #{}]", bob.id), "user #:bob]")
    };
    let handle = api.for_appointment(booked.clone());
    let mut required = AppointmentsConfig::current();
    required.reviews_require_verified_attendance = true;
    let errors = json!({
        "non_positive_duration": message(api.schedule("X").lasting(0).into_data()),
        "duration_too_long": message(api.schedule("X").lasting(525_601).into_data()),
        "ends_before_start": message(api.schedule("X").starting_at_in("2026-07-01 10:00", "Europe/Bratislava").until("2026-07-01 09:59").create().await),
        "ends_at_start": message(api.schedule("X").starting_at("2026-07-01T10:00:00Z").until("2026-07-01T10:00:00Z").create().await),
        "reschedule_duration": message(handle.reschedule_with(Reschedule::to(utc("2026-08-02 10:00")).lasting(-5)).await),
        "interval": message(RecurrenceRule::daily().interval(0).validate()),
        "count": message(RecurrenceRule::daily().count(-2).validate()),
        "weekday": message(RecurrenceRule::weekly().on_weekdays([1, 8]).validate()),
        "transition": message(handle.transition(Status::Completed).await),
        "duplicate_in_appointment": relative(message(handle.participants().add(r(&ada)).await)),
        "duplicate_in_new_booking": relative(message(api.schedule("Twice").starting_at("2026-08-03 10:00").with_participant(r(&bob)).with_participant(r(&bob)).create().await)),
        "participant_not_found": relative(message(handle.participants().remove(r(&bob)).await)),
        "scheduling_conflict": message(api.schedule("Clash").starting_at("2026-08-01 10:30").with_participant(r(&ada)).prevent_conflicts(true).create().await),
        "cannot_review": relative(message(required.scope(booked.review(r(&bob))).await)),
    });

    // An events + approval-sync scenario.
    RECORDING.store(true, Ordering::SeqCst);
    let request = api
        .schedule("Booking request")
        .starting_at("2026-09-01 09:00")
        .with_participant_as(&r(&ada), ParticipantRole::Organiser)
        .with_participant(r(&bob))
        .require_approval_from([r(&ada)], ApprovalRule::Unanimous, None)
        .create()
        .await?;
    approvals()
        .await?
        .approve(Approve::new(request.model_ref(), r(&ada)))
        .await?;
    let request = Appointment::query()
        .filter(Appointment::id.eq(request.id))
        .first_or_fail()
        .await?;
    let bratislava = TimeZone::get("Europe/Bratislava").expect("zone");
    let moved = utc("2026-09-02 09:00");
    assert_eq!(local(&moved.to_zoned_datetime(bratislava)), "2026-09-02T11:00:00+02:00");
    let request = api.for_appointment(request).reschedule(moved).await?;
    api.for_appointment(request.clone())
        .participants()
        .remove(r(&bob))
        .await?;
    api.for_appointment(request.clone())
        .participants()
        .add_as(&r(&bob), Some(ParticipantRole::Optional), Map::new())
        .await?;
    let request = api.for_appointment(request).complete().await?;
    let request = api.for_appointment(request).complete().await?;

    let declined = api
        .schedule("Declined request")
        .starting_at("2026-09-03 09:00")
        .require_approval_from([r(&bob)], ApprovalRule::Unanimous, None)
        .create()
        .await?;
    approvals()
        .await?
        .reject(Reject::new(declined.model_ref(), r(&bob)))
        .await?;

    let mut enforcing = AppointmentsConfig::current();
    enforcing.approvals_enforce_transitions = true;
    let guarded = enforcing
        .scope(async {
            let mut guarded = api
                .schedule("Guarded request")
                .starting_at("2026-09-04 09:00")
                .require_approval_from([r(&ada)], ApprovalRule::Unanimous, None)
                .create()
                .await?;
            guarded.cancel().await?;
            approvals()
                .await
                .map_err(appointments_for_rust_laravel::AppointmentsError::from)?
                .approve(Approve::new(guarded.model_ref(), r(&ada)))
                .await?;
            Ok::<_, appointments_for_rust_laravel::AppointmentsError>(guarded)
        })
        .await?;

    let series = api
        .create_recurring(
            AppointmentData::new("Series", utc("2026-10-19 07:00"))
                .timezone("Europe/Bratislava")
                .participant(ParticipantData::new(r(&bob))),
            Some(RecurrenceRule::weekly().count(2)),
        )
        .await?;
    RECORDING.store(false, Ordering::SeqCst);

    let events: Vec<Value> = common::EVENTS
        .lock()
        .expect("events")
        .iter()
        .map(|event| {
            let mut event = event.as_object().expect("an event").clone();
            if let Some(id) = event.get("appointment").and_then(Value::as_i64) {
                event.insert("appointment".to_owned(), json!(id - booked.id + 1));
            }
            if let Some((kind, id)) = event
                .get("participant")
                .and_then(Value::as_str)
                .and_then(|participant| participant.split_once('#'))
                .map(|(kind, id)| (kind.to_owned(), id.parse::<i64>().expect("an id")))
            {
                event.insert("participant".to_owned(), json!(format!("{kind}#{}", id - ada.id + 1)));
            }
            Value::Object(event)
        })
        .collect();

    let after = async |appointment: &Appointment| -> laravel::Result<Value> {
        let fresh = Appointment::query()
            .filter(Appointment::id.eq(appointment.id))
            .first_or_fail()
            .await?;
        let mut meta = fresh.meta.clone();
        if let Some(decided) = meta
            .as_mut()
            .and_then(|meta| meta.get_mut("approval_decided_by"))
            .and_then(Value::as_object_mut)
            && let Some(id) = decided.get("id").and_then(Value::as_i64)
        {
            decided.insert("id".to_owned(), json!(format!("user#{}", id - ada.id + 1)));
        }
        Ok(json!({"status": fresh.status, "meta": meta}))
    };
    let first_group = series.first().and_then(|first| first.recurrence_group);
    let outcomes = json!({
        "approved": after(&request).await?,
        "declined": after(&declined).await?,
        "guarded": after(&guarded).await?,
        "series": series.iter().map(|appointment| json!({
            "starts_at": stamp(appointment.starts_at),
            "local": local(&appointment.starts_at_local()),
            "same_group": appointment.recurrence_group == first_group,
        })).collect::<Vec<_>>(),
    });

    let actual = json!({
        "moments": moments,
        "bookings": bookings,
        "statuses": statuses,
        "errors": errors,
        "events": events,
        "outcomes": outcomes,
    });
    testing_for_rust_laravel::goldens::assert_bytes_match(
        DIR,
        "contract/scheduling.json",
        php_json(&actual).as_bytes(),
    );
    Ok(())
}

/// A factory-like appointment with the PHP fixture's defaults: 2026-07-01 09:00 UTC, an hour.
async fn make(uuid: &str, name: &str) -> laravel::Result<Appointment> {
    create!(Appointment {
        uuid: uuid.parse::<laravel::str::Uuid>().expect("a uuid"),
        name: name.to_owned(),
        status: Status::Pending,
        starts_at: utc("2026-07-01 09:00"),
        duration_minutes: Some(60),
    })
    .await
}

async fn ics(appointment: &Appointment) -> laravel::Result<String> {
    Ok(appointment.to_ics().await?)
}

// One scenario, step for step as the PHP fixture test records it.
#[allow(clippy::too_many_lines)]
#[laravel::test(app = create_with_app_url)]
async fn ics_documents_match_the_php_twin(app: Application) -> laravel::Result<()> {
    if !common::on_sqlite() {
        return Ok(());
    }
    app.travel_to(utc("2026-06-15 10:00:00"));
    let golden = testing_for_rust_laravel::goldens::json(DIR, "contract/ics.json");
    let mut documents = Map::new();

    let mut basic = make("0190a1b2-0000-7000-8000-000000000001", "Kickoff").await?;
    basic.description = Some("Notes".to_owned());
    documents.insert("basic".to_owned(), json!(ics(&basic).await?));

    let mut escaping = make("0190a1b2-0000-7000-8000-000000000002", "A, B; C\\D\nE").await?;
    escaping.description = Some("Line one\r\nLine two\rLine three\nEnd \x07bell\x1B esc\tTab\x7F".to_owned());
    documents.insert("escaping".to_owned(), json!(ics(&escaping).await?));

    let mut folding = make("0190a1b2-0000-7000-8000-000000000003", &"x".repeat(200)).await?;
    folding.description = Some("Žltá ruža € 😀 ".repeat(12));
    documents.insert("folding".to_owned(), json!(ics(&folding).await?));

    let mut meta_location = make("0190a1b2-0000-7000-8000-000000000004", "Meta venue").await?;
    meta_location.meta = Some(json!({"location": "HQ; 2nd floor"}));
    documents.insert("meta_location".to_owned(), json!(ics(&meta_location).await?));

    let points: [(&str, &str); 9] = [
        ("51.5074", "-0.1278"),
        ("48.1234565", "17.1234565"),
        ("-33.8688", "151.2093"),
        ("0.0000005", "-0.0000005"),
        ("89.9999995", "-179.9999995"),
        ("10", "20"),
        ("-12.3456785", "45.6789015"),
        ("0.0000004", "-0.0000004"),
        ("-0.0000049", "0.0000051"),
    ];
    let mut geo = Vec::new();
    for (index, (latitude, longitude)) in points.iter().enumerate() {
        let appointment = create!(Appointment {
            uuid: format!("0190a1b2-0000-7000-8000-0000000001{index:02}")
                .parse::<laravel::str::Uuid>()
                .expect("a uuid"),
            name: "Clinic",
            status: Status::Pending,
            starts_at: utc("2026-07-01 09:00"),
            duration_minutes: Some(60),
            location: Some("Clinic A".to_owned()),
            meta: Some(json!({"location": "Old meta venue"})),
            latitude: Some(latitude.parse::<Decimal>().expect("decimal")),
            longitude: Some(longitude.parse::<Decimal>().expect("decimal")),
        })
        .await?;
        let fresh = Appointment::query()
            .filter(Appointment::id.eq(appointment.id))
            .first_or_fail()
            .await?;
        geo.push(json!(ics(&fresh).await?));
    }
    documents.insert("geo".to_owned(), Value::Array(geo));

    let organiser = make("0190a1b2-0000-7000-8000-000000000005", "Organised").await?;
    organiser
        .add_contact(
            ContactData::email("desk@example.com")
                .name("Front\r\ndesk\x07; \"main\"")
                .primary(true),
        )
        .await
        .map_err(laravel::Error::from)?;
    let ada = user("Ada, Lovelace").await?;
    ada.add_email("ada@example.com", None, true)
        .await
        .map_err(laravel::Error::from)?;
    let bob = user("").await?;
    bob.add_email("bob@example.com", None, true)
        .await
        .map_err(laravel::Error::from)?;
    let no_email = user("No email").await?;
    let api = appointments().await?;
    for participant in [&ada, &no_email, &bob] {
        api.for_appointment(organiser.clone())
            .participants()
            .add(r(participant))
            .await?;
    }
    documents.insert("organizer_and_attendees".to_owned(), json!(ics(&organiser).await?));

    let labelled = make("0190a1b2-0000-7000-8000-000000000006", "Labelled").await?;
    labelled
        .add_email("front@example.com", Some("Front desk"), true)
        .await
        .map_err(laravel::Error::from)?;
    documents.insert("organizer_label".to_owned(), json!(ics(&labelled).await?));

    let mut statuses = Map::new();
    for (index, status) in Status::ALL.iter().enumerate() {
        let appointment = create!(Appointment {
            uuid: format!("0190a1b2-0000-7000-8000-0000000002{index:02}")
                .parse::<laravel::str::Uuid>()
                .expect("a uuid"),
            name: "Status",
            status: *status,
            starts_at: utc("2026-07-01 09:00"),
            duration_minutes: Some(60),
        })
        .await?;
        statuses.insert(status.as_str().to_owned(), json!(ics(&appointment).await?));
    }
    documents.insert("statuses".to_owned(), Value::Object(statuses));

    let first = create!(Appointment {
        uuid: "0190a1b2-0000-7000-8000-000000000007"
            .parse::<laravel::str::Uuid>()
            .expect("a uuid"),
        name: "First",
        status: Status::Pending,
        starts_at: utc("2026-07-02 07:00"),
        duration_minutes: Some(30),
    })
    .await?;
    let second = create!(Appointment {
        uuid: "0190a1b2-0000-7000-8000-000000000008"
            .parse::<laravel::str::Uuid>()
            .expect("a uuid"),
        name: "Second",
        status: Status::Pending,
        starts_at: utc("2026-07-03 23:30"),
        duration_minutes: Some(45),
    })
    .await?;
    documents.insert("feed".to_owned(), json!(api.ics(&[first, second]).await?));

    for (key, document) in &documents {
        assert_eq!(&golden[key], document, "ics document [{key}]");
    }
    let mut keys: Vec<String> = documents.keys().cloned().collect();
    keys.push("without_app_url".to_owned());
    let golden_keys: Vec<String> = golden.as_object().expect("documents").keys().cloned().collect();
    assert_eq!(golden_keys, keys);
    Ok(())
}

#[laravel::test(app = create_without_app_url)]
async fn an_ics_uid_without_app_url_uses_the_package_name(app: Application) -> laravel::Result<()> {
    if !common::on_sqlite() {
        return Ok(());
    }
    app.travel_to(utc("2026-06-15 10:00:00"));
    let golden = testing_for_rust_laravel::goldens::json(DIR, "contract/ics.json");
    let appointment = make("0190a1b2-0000-7000-8000-000000000009", "No host").await?;
    assert_eq!(golden["without_app_url"], json!(ics(&appointment).await?));
    Ok(())
}

#[laravel::test(app = create)]
async fn no_class_name_reaches_an_event_or_the_ics(_app: Application) -> laravel::Result<()> {
    let ada = user("Ada").await?;
    let appointment = appointments()
        .await?
        .schedule("Kickoff")
        .with_participant(r(&ada))
        .create()
        .await?;
    let participant = appointment.participants().first_or_fail().await?;
    testing_for_rust_laravel::json::assert_no_class_names(&serde_json::to_value(&appointment)?);
    testing_for_rust_laravel::json::assert_no_class_names(&serde_json::to_value(&participant)?);
    assert_eq!(participant.participant_type, "user");
    let ics = appointment.to_ics().await?;
    assert!(!ics.contains("::"), "{ics}");
    Ok(())
}

// Q15: the PHP twin's `0004` moves MySQL instants to `DATETIME`; the steps stay aligned.
#[laravel::test(app = create)]
async fn the_migration_steps_match_the_php_twin(_app: Application) -> laravel::Result<()> {
    let ran: Vec<String> = laravel::db::table("migrations")
        .order_by(laravel::db::col("id").asc())
        .pluck("migration")
        .await?;
    let ours: Vec<&String> = ran.iter().filter(|name| name.contains("appointment")).collect();
    assert_eq!(ours.len(), 4, "{ours:?}");
    assert!(
        ours.last()
            .is_some_and(|name| name.ends_with("store_appointment_instants_as_datetime")),
        "{ours:?}"
    );
    Ok(())
}

// Q15: every instant column is a MySQL `DATETIME`, as the PHP twin's `instants.mysql.json` says
// (the type without its precision: PHP's `type_name`).
#[laravel::test(app = create)]
async fn the_mysql_instants_match_the_php_twin(_app: Application) -> laravel::Result<()> {
    if std::env::var("DB_CONNECTION").as_deref() != Ok("mysql") {
        return Ok(());
    }
    let connection = laravel::db::default_connection()?;
    let mut instants = Map::new();
    for table in ["appointments", "appointment_participants"] {
        let mut columns = Vec::new();
        for column in connection.schema().columns(table).await? {
            let base = column.type_name.to_lowercase();
            let base = base.split('(').next().unwrap_or_default().to_owned();
            if ["date", "datetime", "time", "timestamp", "year"].contains(&base.as_str()) {
                columns.push(json!({"name": column.name, "type": base, "nullable": column.nullable}));
            }
        }
        instants.insert(table.to_owned(), Value::Array(columns));
    }
    assert_eq!(
        Value::Object(instants),
        testing_for_rust_laravel::goldens::json(DIR, "contract/instants.mysql.json")
    );
    Ok(())
}

// Q15: a booking past 2038-01-19 (a MySQL `TIMESTAMP`'s end) is stored and read back.
#[laravel::test(app = create)]
async fn a_booking_past_2038_is_stored(_app: Application) -> laravel::Result<()> {
    let booked = appointments()
        .await?
        .schedule("Far future")
        .starting_at("2040-03-01 09:00")
        .lasting(60)
        .create()
        .await?;
    let fresh = Appointment::find(booked.id).await?.expect("stored");
    assert_eq!(fresh.starts_at, utc("2040-03-01 09:00"));
    assert_eq!(fresh.ends_at, Some(utc("2040-03-01 10:00")));
    Ok(())
}
