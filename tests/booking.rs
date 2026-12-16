//! Booking: the builder, the stored row, time zones, durations, conflicts, recurrence, the scopes
//! and soft deletes.

// Host models with integer keys: the `uuid-keys` / `ulid-keys` builds run tests/participant_keys.rs.
#![cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))]

mod common;

use appointments_for_rust_laravel::{
    Appointment, AppointmentData, AppointmentsConfig, AppointmentsError, Frequency, HasAppointments, Participant,
    ParticipantData, ParticipantRole, RecurrenceRule, Status, When, appointments,
};
use common::{r, room, user, utc};
use geolocation_for_rust_laravel::{Coordinates, HasLocation};
use laravel::model::Model;
use laravel::testing::prelude::*;
use laravel::time::tz::TimeZone;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::{Map, json};

fn create() -> Application {
    common::create()
}

#[laravel::test(app = create)]
async fn the_builder_stores_every_field(app: Application) -> laravel::Result<()> {
    app.travel_to(utc("2026-06-15 10:00:00"));
    let ada = user("Ada").await?;
    let mut meta = Map::new();
    meta.insert("kind".to_owned(), json!("intro"));
    let appointment = appointments()
        .await?
        .schedule("Kickoff")
        .starting_at_in("2026-07-01 09:00", "Europe/Bratislava")
        .lasting(45)
        .described_as("First call")
        .with_meta(meta)
        .with_status(Status::Confirmed)
        .with_participant_as(&r(&ada), ParticipantRole::Organiser)
        .located(48.1486, 17.1077, Some("Office"))
        .with_contact_email("desk@example.com", Some("Desk"), true)
        .with_contact_phone("+421900123456", None, false)
        .create()
        .await?;
    let stored = Appointment::find(appointment.id).await?.expect("stored");
    assert_eq!(stored.name, "Kickoff");
    assert_eq!(stored.description.as_deref(), Some("First call"));
    assert_eq!(stored.status, Status::Confirmed);
    assert_eq!(stored.timezone.as_deref(), Some("Europe/Bratislava"));
    assert_eq!(stored.starts_at, utc("2026-07-01 07:00"));
    assert_eq!(stored.ends_at, Some(utc("2026-07-01 07:45")));
    assert_eq!(stored.duration_minutes, Some(45));
    assert_eq!(stored.duration_in_minutes(), 45);
    assert_eq!(stored.duration().as_secs(), 45 * 60);
    assert_eq!(stored.location.as_deref(), Some("Office"));
    assert_eq!(stored.meta, Some(json!({"kind": "intro"})));
    assert!(!stored.uuid.is_nil());
    assert_eq!(
        stored.starts_at_local().strftime("%H:%M %:z").to_string(),
        "09:00 +02:00"
    );
    assert_eq!(
        stored.ends_at_local().map(|end| end.strftime("%H:%M").to_string()),
        Some("09:45".to_owned())
    );
    let coordinates = stored
        .coordinates()
        .map_err(laravel::Error::from)?
        .expect("coordinates");
    assert!((coordinates.latitude() - 48.1486).abs() < 1e-9);
    let vienna = Coordinates::new(48.2082, 16.3738).map_err(laravel::Error::from)?;
    let distance = stored.distance_from(&vienna).expect("a distance");
    assert!((50.0..60.0).contains(&distance), "{distance}");
    let rows = stored.participants().get().await?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].role, Some(ParticipantRole::Organiser));
    assert_eq!(rows[0].participant(), r(&ada));
    assert_eq!(rows[0].appointment().await?.map(|a| a.id), Some(stored.id));
    let contacts = contacts_for_rust_laravel::ContactBook::new(stored.model_ref())
        .primary("email")
        .await
        .map_err(laravel::Error::from)?;
    assert_eq!(
        contacts.and_then(|contact| contact.value),
        Some("desk@example.com".to_owned())
    );
    Ok(())
}

#[laravel::test(app = create)]
async fn the_venue_can_be_set_without_coordinates_or_from_them(_app: Application) -> laravel::Result<()> {
    let api = appointments().await?;
    let named = api.schedule("Named").venue("Room 1").create().await?;
    assert_eq!(named.location.as_deref(), Some("Room 1"));
    assert!(named.coordinates().map_err(laravel::Error::from)?.is_none());
    assert!(
        named
            .distance_from(&Coordinates::new(0.0, 0.0).map_err(laravel::Error::from)?)
            .is_none()
    );
    let placed = api
        .schedule("Placed")
        .at(Coordinates::new(-33.8688, 151.2093).map_err(laravel::Error::from)?)
        .located(10.0, 20.0, None)
        .create()
        .await?;
    assert!(placed.location.is_none());
    assert!((placed.latitude().expect("latitude") - 10.0).abs() < 1e-9);
    let error = api.schedule("Nowhere").located(91.0, 0.0, Some("Pole")).create().await;
    assert!(
        matches!(error, Err(AppointmentsError::InvalidCoordinates { .. })),
        "{error:?}"
    );
    Ok(())
}

#[laravel::test(app = create)]
async fn the_first_builder_error_wins(_app: Application) -> laravel::Result<()> {
    let api = appointments().await?;
    let error = api
        .schedule("X")
        .lasting(0)
        .starting_at("tomorrow 9am")
        .create()
        .await
        .expect_err("refused");
    assert_eq!(
        error.to_string(),
        "An appointment must last at least one minute; 0 given."
    );
    let error = api
        .schedule("X")
        .starting_at("next monday")
        .create()
        .await
        .expect_err("refused");
    assert_eq!(
        error.to_string(),
        "The moment [next monday] is not an ISO 8601 date or date-time."
    );
    let error = api
        .schedule("X")
        .starting_at_in("2026-07-01 10:00", "Mars/Base")
        .create()
        .await
        .expect_err("refused");
    assert_eq!(error.to_string(), "Unknown or bad timezone (Mars/Base)");
    let error = api
        .schedule("X")
        .starting_at("2026-07-01 10:00")
        .until("soon")
        .create_recurring()
        .await
        .expect_err("refused");
    assert!(matches!(error, AppointmentsError::InvalidMoment { .. }));
    let error = api
        .create(AppointmentData::new("X", utc("2026-07-01 10:00")).timezone("Nowhere/Land"))
        .await
        .expect_err("refused");
    assert!(matches!(error, AppointmentsError::InvalidTimezone { .. }));
    assert_eq!(Appointment::query().count().await?, 0);
    Ok(())
}

#[laravel::test(app = create)]
async fn moments_come_as_instants_zoned_moments_or_text(_app: Application) -> laravel::Result<()> {
    let instant = utc("2026-07-01 10:00");
    assert_eq!(
        When::from(instant)
            .in_zone("Europe/Bratislava")
            .map_err(laravel::Error::from)?
            .timestamp(),
        instant
    );
    let zoned = instant.to_zoned_datetime(TimeZone::get("Asia/Tokyo").expect("zone"));
    assert_eq!(When::from(&zoned).in_zone("UTC").map_err(laravel::Error::from)?, zoned);
    assert_eq!(
        When::from("2026-07-01".to_owned())
            .in_zone("Asia/Tokyo")
            .map_err(laravel::Error::from)?
            .timestamp(),
        utc("2026-06-30 15:00")
    );
    let data = appointments()
        .await?
        .schedule("X")
        .starting_at(zoned.clone())
        .until(utc("2026-07-01 11:30:59"))
        .into_data()
        .map_err(laravel::Error::from)?;
    assert_eq!(data.duration_minutes, Some(90));
    assert_eq!(data.starts_at, instant);
    Ok(())
}

#[laravel::test(app = create)]
async fn data_validates_its_duration_and_carries_its_participants(_app: Application) -> laravel::Result<()> {
    let ada = user("Ada").await?;
    let error = appointments()
        .await?
        .create(AppointmentData::new("X", utc("2026-07-01 10:00")).duration_minutes(0))
        .await
        .expect_err("refused");
    assert_eq!(
        error.to_string(),
        "An appointment must last at least one minute; 0 given."
    );
    let data = AppointmentData::new("X", utc("2026-07-01 10:00"))
        .participant(ParticipantData::from(&r(&ada)).role(ParticipantRole::Optional))
        .prevent_conflicts()
        .recurring(RecurrenceRule::daily().count(2));
    assert!(data.prevent_conflicts);
    let group = laravel::str::uuid();
    let occurrence = data.for_occurrence(utc("2026-07-02 10:00"), Some(group));
    assert!(occurrence.recurrence.is_none());
    assert_eq!(occurrence.recurrence_group, Some(group));
    assert_eq!(occurrence.participants, data.participants);
    let five = ParticipantData::new(ModelRef::new("user", "5"));
    assert!(five.is_same_participant_as(&ParticipantData::new(ModelRef::new("user", 5))));
    assert!(!five.is_same_participant_as(&ParticipantData::new(ModelRef::new("room", 5))));
    let padded = ParticipantData::new(ModelRef::new("user", "05"));
    assert!(!padded.is_same_participant_as(&ParticipantData::new(ModelRef::new("user", 5))));
    let odd = ParticipantData::new(ModelRef::new("user", "abc"));
    assert!(odd.is_same_participant_as(&odd.clone()));
    assert!(
        ParticipantData::new(ModelRef::new("user", 1))
            .meta(Map::new())
            .meta
            .is_none()
    );
    Ok(())
}

#[laravel::test(app = create)]
async fn only_canonical_keys_name_a_participant(_app: Application) -> laravel::Result<()> {
    let ada = user("Ada").await?;
    let api = appointments().await?;
    let spelled = ModelRef::new("user", ada.id.to_string());
    let appointment = api
        .schedule("Keys")
        .starting_at("2026-07-01 10:00")
        .with_participant(spelled.clone())
        .create()
        .await?;
    let rows = appointment.participants().get().await?;
    assert_eq!(rows[0].participant_id, ada.id);
    assert!(
        api.for_appointment(appointment.clone())
            .participants()
            .has(spelled)
            .await?
    );
    for other in [format!("0{}", ada.id), format!("+{}", ada.id), format!(" {}", ada.id)] {
        let other = ModelRef::new("user", other);
        assert!(
            !api.for_appointment(appointment.clone())
                .participants()
                .has(other.clone())
                .await?
        );
        let error = api
            .schedule("Spelled")
            .starting_at("2026-07-02 10:00")
            .with_participant(other.clone())
            .create()
            .await
            .expect_err("refused");
        assert!(
            matches!(error, AppointmentsError::UnsupportedKey(_)),
            "{other:?}: {error}"
        );
    }
    let uuid = ModelRef::new("user", "0190a1b2-0000-7000-8000-000000000001");
    assert!(
        !api.for_appointment(appointment.clone())
            .participants()
            .has(uuid.clone())
            .await?
    );
    let error = api
        .schedule("Uuid")
        .with_participant(uuid.clone())
        .create()
        .await
        .expect_err("refused");
    assert_eq!(
        error.to_string(),
        "Only integer model keys are supported, [user#0190a1b2-0000-7000-8000-000000000001] given."
    );
    assert!(
        Appointment::live()
            .filter(Appointment::for_participant(&uuid))
            .get()
            .await?
            .is_empty()
    );
    assert!(
        Participant::query()
            .filter(Participant::of(&uuid))
            .get()
            .await?
            .is_empty()
    );
    Ok(())
}

#[laravel::test(app = create)]
async fn conflicts_skip_cancelled_declined_trashed_and_the_ignored_one(_app: Application) -> laravel::Result<()> {
    let ada = user("Ada").await?;
    let api = appointments().await?;
    let book = async |name: &str, start: &str, status: Status| {
        api.schedule(name)
            .starting_at(start)
            .lasting(60)
            .with_status(status)
            .with_participant(r(&ada))
            .create()
            .await
    };
    let live = book("Live", "2026-07-01 10:00", Status::Pending).await?;
    book("Cancelled", "2026-07-01 10:00", Status::Cancelled).await?;
    book("Declined", "2026-07-01 10:00", Status::Declined).await?;
    let mut trashed = book("Trashed", "2026-07-01 10:00", Status::Confirmed).await?;
    trashed.trash().await?;
    assert!(trashed.trashed());

    let window = (utc("2026-07-01 10:30"), utc("2026-07-01 11:30"));
    let found = api.conflicts(&r(&ada), window.0, window.1, None).await?;
    assert_eq!(found.iter().map(|a| a.id).collect::<Vec<_>>(), vec![live.id]);
    assert!(!api.is_available(&r(&ada), window.0, window.1, None).await?);
    assert!(api.is_available(&r(&ada), window.0, window.1, Some(&live)).await?);
    // Touching ranges don't overlap.
    assert!(
        api.is_available(&r(&ada), utc("2026-07-01 11:00"), utc("2026-07-01 12:00"), None)
            .await?
    );
    assert!(
        api.is_available(&r(&ada), utc("2026-07-01 09:00"), utc("2026-07-01 10:00"), None)
            .await?
    );
    let bob = user("Bob").await?;
    assert!(api.is_available(&r(&bob), window.0, window.1, None).await?);
    Ok(())
}

#[laravel::test(app = create)]
async fn preventing_conflicts_refuses_a_clash_and_writes_nothing(_app: Application) -> laravel::Result<()> {
    let ada = user("Ada").await?;
    let hall = room("Hall").await?;
    let api = appointments().await?;
    api.schedule("First")
        .starting_at("2026-07-01 10:00")
        .with_participant(r(&ada))
        .create()
        .await?;
    let error = api
        .schedule("Second")
        .starting_at("2026-07-01 10:30")
        .with_participant(r(&hall))
        .with_participant(r(&ada))
        .with_contact_email("x@example.com", None, true)
        .prevent_conflicts(true)
        .create()
        .await
        .expect_err("a clash");
    let AppointmentsError::SchedulingConflict { conflicts } = &error else {
        panic!("{error:?}");
    };
    assert_eq!(conflicts.len(), 1);
    assert_eq!(Appointment::query().count().await?, 1);
    assert_eq!(Participant::query().count().await?, 1);
    // Without prevention, a clash is booked.
    api.schedule("Third")
        .starting_at("2026-07-01 10:30")
        .with_participant(r(&ada))
        .create()
        .await?;
    assert_eq!(Appointment::query().count().await?, 2);
    Ok(())
}

fn create_preventing() -> Application {
    common::create_with(&[("APPOINTMENTS_PREVENT_CONFLICTS", "true")])
}

#[laravel::test(app = create_preventing)]
async fn the_config_switch_prevents_conflicts_everywhere(_app: Application) -> laravel::Result<()> {
    let ada = user("Ada").await?;
    let api = appointments().await?;
    let first = api
        .schedule("First")
        .starting_at("2026-07-01 10:00")
        .with_participant(r(&ada))
        .create()
        .await?;
    let clash = api
        .schedule("Second")
        .starting_at("2026-07-01 10:30")
        .with_participant(r(&ada))
        .create()
        .await;
    assert!(matches!(clash, Err(AppointmentsError::SchedulingConflict { .. })));
    let other = api.schedule("Other").starting_at("2026-07-01 12:00").create().await?;
    let joined = api.for_appointment(other.clone()).participants().add(r(&ada)).await?;
    assert_eq!(joined.appointment_id, other.id);
    let moved = api.for_appointment(other).reschedule(utc("2026-07-01 10:15")).await;
    assert!(
        matches!(moved, Err(AppointmentsError::SchedulingConflict { .. })),
        "{moved:?}"
    );
    // Moving within its own slot never conflicts with itself.
    api.for_appointment(first).reschedule(utc("2026-07-01 10:05")).await?;
    // An unregistered participant type can't be locked, so it is refused.
    let error = api
        .schedule("Ghost")
        .starting_at("2026-07-02 10:00")
        .with_participant(ModelRef::new("ghost", 1))
        .create()
        .await
        .expect_err("refused");
    assert_eq!(
        error.to_string(),
        "Participants of type [ghost] are not registered: add AppointmentsServiceProvider::new().participant::<ghost>() to lock their rows."
    );
    // Q40: a host setup error, so a 500 the framework reports, not a 422 the client sees.
    assert_eq!(laravel::Error::from(error).status().as_u16(), 500);
    Ok(())
}

#[laravel::test(app = create)]
async fn a_recurring_series_shares_a_group_and_is_all_or_nothing(_app: Application) -> laravel::Result<()> {
    let ada = user("Ada").await?;
    let api = appointments().await?;
    let series = api
        .schedule("Standup")
        .starting_at_in("2026-10-19 09:00", "Europe/Bratislava")
        .lasting(15)
        .with_participant(r(&ada))
        .recurring(RecurrenceRule::weekly().count(3))
        .create_recurring()
        .await?;
    assert_eq!(series.len(), 3);
    assert!(series.iter().all(|a| a.recurrence_group == series[0].recurrence_group));
    assert!(series[0].recurrence_group.is_some());
    let local: Vec<String> = series
        .iter()
        .map(|a| a.starts_at_local().strftime("%m-%d %H:%M %:z").to_string())
        .collect();
    assert_eq!(
        local,
        ["10-19 09:00 +02:00", "10-26 09:00 +01:00", "11-02 09:00 +01:00"]
    );

    // A clash in the third week keeps none of the series.
    api.schedule("Blocker")
        .starting_at_in("2026-11-16 09:05", "Europe/Bratislava")
        .with_participant(r(&ada))
        .create()
        .await?;
    let before = Appointment::query().count().await?;
    let error = api
        .create_recurring(
            AppointmentData::new("Weekly", utc("2026-11-02 08:00"))
                .timezone("Europe/Bratislava")
                .participant(ParticipantData::new(r(&ada)))
                .prevent_conflicts(),
            Some(RecurrenceRule::weekly().count(4)),
        )
        .await;
    // The 11-02 slot clashes with the series above already.
    assert!(matches!(error, Err(AppointmentsError::SchedulingConflict { .. })));
    assert_eq!(Appointment::query().count().await?, before);

    // Without a rule, the "series" is the single appointment.
    let single = api.schedule("Once").create_recurring().await?;
    assert_eq!(single.len(), 1);
    assert!(single[0].recurrence_group.is_none());
    let invalid = api
        .create_recurring(
            AppointmentData::new("X", utc("2026-07-01 10:00")),
            Some(RecurrenceRule::daily().interval(0)),
        )
        .await;
    assert!(matches!(
        invalid,
        Err(AppointmentsError::InvalidInterval { interval: 0 })
    ));
    let zone = api
        .create_recurring(
            AppointmentData::new("X", utc("2026-07-01 10:00")).timezone("Nowhere"),
            Some(RecurrenceRule::daily()),
        )
        .await;
    assert!(matches!(zone, Err(AppointmentsError::InvalidTimezone { .. })));
    Ok(())
}

#[laravel::test(app = create)]
async fn occurrences_preview_a_rule_without_writing(_app: Application) -> laravel::Result<()> {
    let api = appointments().await?;
    let start = utc("2026-07-06 09:00").to_zoned_datetime(TimeZone::UTC);
    let occurrences = api.occurrences(&start, &RecurrenceRule::monthly().count(2).interval(1))?;
    assert_eq!(occurrences.len(), 2);
    let weekdays = api.occurrences(
        &start,
        &RecurrenceRule::new(Frequency::Daily).on_weekdays([6, 7]).count(2),
    )?;
    assert_eq!(
        weekdays
            .iter()
            .map(|d| d.strftime("%a").to_string())
            .collect::<Vec<_>>(),
        ["Sat", "Sun"]
    );
    let mut small = AppointmentsConfig::current();
    small.recurrence_max_occurrences = "2".to_owned();
    let capped = small
        .scope(async { api.occurrences(&start, &RecurrenceRule::daily()) })
        .await?;
    assert_eq!(capped.len(), 2);
    assert!(
        api.occurrences(&start, &RecurrenceRule::weekly().on_weekdays([0]))
            .is_err()
    );
    assert!(api.occurrences(&start, &RecurrenceRule::weekly().count(0)).is_err());
    assert_eq!(Appointment::query().count().await?, 0);
    Ok(())
}

#[laravel::test(app = create)]
async fn the_scopes_read_like_the_php_twin(app: Application) -> laravel::Result<()> {
    app.travel_to(utc("2026-07-01 12:00"));
    let ada = user("Ada").await?;
    let api = appointments().await?;
    let past = api.schedule("Past").starting_at("2026-07-01 09:00").create().await?;
    let soon = api
        .schedule("Soon")
        .starting_at("2026-07-02 09:00")
        .with_status(Status::Confirmed)
        .with_participant(r(&ada))
        .create()
        .await?;
    let later = api.schedule("Later").starting_at("2026-07-10 09:00").create().await?;
    let ids = |list: Vec<Appointment>| list.into_iter().map(|a| a.id).collect::<Vec<_>>();
    let ordered = Appointment::live().order_by(Appointment::starts_at.asc());
    assert_eq!(
        ids(ordered.clone().filter(Appointment::upcoming()).get().await?),
        vec![soon.id, later.id]
    );
    assert_eq!(
        ids(ordered.clone().filter(Appointment::past()).get().await?),
        vec![past.id]
    );
    assert_eq!(
        ids(ordered
            .clone()
            .filter(Appointment::between(utc("2026-07-01 09:00"), utc("2026-07-02 09:00")))
            .get()
            .await?),
        vec![past.id, soon.id]
    );
    assert_eq!(
        ids(ordered
            .clone()
            .filter(Appointment::overlapping(
                utc("2026-07-02 09:30"),
                utc("2026-07-02 11:00")
            ))
            .get()
            .await?),
        vec![soon.id]
    );
    assert_eq!(
        ids(ordered
            .clone()
            .filter(Appointment::with_status([Status::Confirmed]))
            .get()
            .await?),
        vec![soon.id]
    );
    assert_eq!(
        ids(ordered
            .clone()
            .filter(Appointment::for_participant(&r(&ada)))
            .get()
            .await?),
        vec![soon.id]
    );
    assert_eq!(ids(ada.appointments().get().await?), vec![soon.id]);
    assert_eq!(ada.appointment_participations().count().await?, 1);

    // Soft deletes: package reads skip trashed rows; the generated query reads them all.
    let mut trashed = later;
    trashed.trash().await?;
    assert_eq!(Appointment::live().count().await?, 2);
    assert_eq!(Appointment::query().count().await?, 3);
    assert_eq!(
        Appointment::query().filter(Appointment::only_trashed()).count().await?,
        1
    );
    trashed.restore().await?;
    assert!(!trashed.trashed());
    assert_eq!(Appointment::live().count().await?, 3);
    assert_eq!(
        Participant::query().filter(Participant::only_trashed()).count().await?,
        0
    );
    Ok(())
}

#[laravel::test(app = create)]
async fn the_saving_hook_keeps_the_end_and_duration_in_sync(_app: Application) -> laravel::Result<()> {
    use laravel::model::{create, update};
    let derived = create!(Appointment {
        name: "End given",
        starts_at: utc("2026-07-01 10:00:00"),
        ends_at: Some(utc("2026-07-01 11:30:30")),
    })
    .await?;
    assert_eq!(derived.duration_minutes, Some(90));
    let defaulted = create!(Appointment {
        name: "Nothing given",
        starts_at: utc("2026-07-01 10:00:00"),
    })
    .await?;
    assert_eq!(defaulted.duration_minutes, Some(60));
    assert_eq!(defaulted.ends_at, Some(utc("2026-07-01 11:00")));
    assert!(defaulted.timezone.is_none());
    assert_eq!(defaulted.resolve_timezone(), "UTC");
    let mut moved = defaulted;
    update!(moved {
        ends_at: None::<laravel::time::Timestamp>,
        duration_minutes: None::<i64>,
    })
    .await?;
    assert_eq!(moved.duration_minutes, Some(60));
    let mut stretched = moved;
    update!(stretched {
        duration_minutes: None::<i64>,
        ends_at: Some(utc("2026-07-01 10:20")),
    })
    .await?;
    assert_eq!(stretched.duration_minutes, Some(20));
    let factory = Appointment::factory().with_status(Status::Completed).create().await?;
    assert_eq!(factory.status, Status::Completed);
    assert_eq!(factory.duration_minutes, Some(60));
    let rows = Participant::factory()
        .for_appointment(&factory)
        .participant(&ModelRef::new("room", 7))
        .role(ParticipantRole::Optional)
        .create()
        .await?;
    assert_eq!((rows.participant_type.as_str(), rows.participant_id), ("room", 7));
    let unkeyed = Participant::factory()
        .participant(&ModelRef::new("room", "x"))
        .create()
        .await?;
    assert_eq!(unkeyed.participant_type, "user");
    let _ = <Appointment as Model>::META.morph;
    Ok(())
}

fn create_zoned() -> Application {
    common::create_with(&[
        ("APPOINTMENTS_TIMEZONE", "europe/bratislava"),
        ("APPOINTMENTS_DEFAULT_DURATION_MINUTES", "30"),
    ])
}

#[laravel::test(app = create_zoned)]
async fn the_configured_zone_and_duration_apply(_app: Application) -> laravel::Result<()> {
    let appointment = appointments()
        .await?
        .schedule("Local")
        .starting_at("2026-07-01 09:00")
        .create()
        .await?;
    assert_eq!(appointment.timezone.as_deref(), Some("Europe/Bratislava"));
    assert_eq!(appointment.starts_at, utc("2026-07-01 07:00"));
    assert_eq!(appointment.duration_minutes, Some(30));
    let config = AppointmentsConfig::current();
    assert_eq!(config.configured_timezone()?, Some("Europe/Bratislava".to_owned()));
    Ok(())
}
