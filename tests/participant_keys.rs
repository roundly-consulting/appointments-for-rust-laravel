//! UUID and ULID participant keys (the `uuid-keys` / `ulid-keys` builds, PHP
//! `APPOINTMENTS_KEY_TYPE=uuid|ulid`): bookings lock the host row, conflicts and lookups compare
//! the canonical key only.

#![cfg(any(feature = "uuid-keys", feature = "ulid-keys"))]

mod common;

use appointments_for_rust_laravel::keys::{self, KEY_TYPE, ParticipantKey};
use appointments_for_rust_laravel::{Appointment, AppointmentsError, ModelRef, Participant, appointments};
use common::{Desk, utc};
use laravel::model::create;
use laravel::testing::prelude::*;

fn create() -> Application {
    common::create()
}

#[cfg(feature = "uuid-keys")]
fn new_key() -> ParticipantKey {
    laravel::str::uuid7()
}

#[cfg(feature = "ulid-keys")]
fn new_key() -> ParticipantKey {
    laravel::str::ulid()
}

async fn desk(name: &str) -> laravel::Result<(Desk, ModelRef)> {
    let id = new_key();
    let desk = create!(Desk {
        id: id,
        name: name.to_owned()
    })
    .await?;
    Ok((desk, ModelRef::new("desk", id)))
}

#[laravel::test(app = create)]
async fn books_locks_and_finds_string_keyed_participants(_app: Application) -> laravel::Result<()> {
    let (_, a) = desk("Desk A").await?;
    let (_, b) = desk("Desk B").await?;
    let api = appointments().await?;
    let booked = api
        .schedule("Stand-up")
        .starting_at("2026-07-01 10:00")
        .lasting(30)
        .with_participant(a.clone())
        .prevent_conflicts(true)
        .create()
        .await?;
    let rows = booked.participants().get().await?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].participant(), a);
    assert_eq!(Some(rows[0].participant_id), keys::parse(&a));

    let clash = api
        .schedule("Clash")
        .starting_at("2026-07-01 10:15")
        .lasting(30)
        .with_participant(a.clone())
        .prevent_conflicts(true)
        .create()
        .await
        .expect_err("double-booked");
    assert!(matches!(clash, AppointmentsError::SchedulingConflict { .. }), "{clash}");
    let elsewhere = api
        .schedule("Elsewhere")
        .starting_at("2026-07-01 10:15")
        .lasting(30)
        .with_participant(b.clone())
        .prevent_conflicts(true)
        .create()
        .await?;

    let (start, end) = (utc("2026-07-01 10:00"), utc("2026-07-01 11:00"));
    assert_eq!(api.conflicts(&a, start, end, None).await?.len(), 1);
    assert!(!api.is_available(&b, start, end, None).await?);
    let of_a = Appointment::live()
        .filter(Appointment::for_participant(&a))
        .get()
        .await?;
    assert_eq!(
        of_a.iter().map(|appointment| appointment.id).collect::<Vec<_>>(),
        vec![booked.id]
    );
    assert_eq!(Participant::query().filter(Participant::of(&b)).count().await?, 1);
    let handle = api.for_appointment(elsewhere.clone());
    assert!(handle.participants().has(b.clone()).await?);
    assert!(!handle.participants().has(a.clone()).await?);
    // The desk's row is read for its name; with no contacts it has no address, so no ATTENDEE.
    let ics = handle.ics().await?;
    assert!(ics.contains("BEGIN:VEVENT") && !ics.contains("ATTENDEE"), "{ics}");
    handle.participants().remove(b.clone()).await?;
    assert!(!handle.participants().has(b).await?);
    Ok(())
}

#[laravel::test(app = create)]
async fn only_the_canonical_spelling_names_a_participant(_app: Application) -> laravel::Result<()> {
    let (_, a) = desk("Desk A").await?;
    let api = appointments().await?;
    let booked = api
        .schedule("Keys")
        .starting_at("2026-07-01 10:00")
        .with_participant(a.clone())
        .create()
        .await?;
    let canonical = a.id.to_string();
    let mut others = vec![format!(" {canonical}"), format!("{{{canonical}}}"), "5".to_owned()];
    if KEY_TYPE == "uuid" {
        others.push(canonical.to_ascii_uppercase());
        others.push(canonical.replace('-', ""));
    } else {
        let lower = ModelRef::new("desk", canonical.to_ascii_lowercase());
        assert_eq!(keys::parse(&lower), keys::parse(&a), "a ULID reads in either case");
        // Upper-case the first letter (a ULID starts with a digit, so the first character won't do).
        let mut mixed = canonical.to_ascii_lowercase();
        if let Some(at) = mixed.find(|c: char| c.is_ascii_lowercase()) {
            mixed.replace_range(at..=at, &mixed[at..=at].to_ascii_uppercase());
            others.push(mixed);
        }
    }
    for spelling in others {
        let other = ModelRef::new("desk", spelling.as_str());
        assert!(keys::parse(&other).is_none(), "{spelling}");
        assert!(
            !api.for_appointment(booked.clone())
                .participants()
                .has(other.clone())
                .await?
        );
        let error = api
            .schedule("Spelled")
            .starting_at("2026-07-02 10:00")
            .with_participant(other)
            .create()
            .await
            .expect_err("refused");
        assert!(
            matches!(error, AppointmentsError::UnsupportedKey(_)),
            "{spelling}: {error}"
        );
        assert!(
            error
                .to_string()
                .starts_with(&format!("Only {} model keys", KEY_TYPE.to_ascii_uppercase()))
        );
    }
    assert!(keys::parse(&ModelRef::new("desk", 5)).is_none(), "an integer key");
    Ok(())
}

#[cfg(feature = "ulid-keys")]
#[laravel::test(app = create)]
async fn ulid_participants_are_stored_lower_case_and_read_in_either_case(_app: Application) -> laravel::Result<()> {
    let (_, a) = desk("Desk A").await?;
    let api = appointments().await?;
    let booked = api
        .schedule("Lower")
        .starting_at("2026-07-01 10:00")
        .with_participant(a.clone())
        .create()
        .await?;
    // PHP's `HasUlids` spelling, so rows either twin wrote match on PostgreSQL and SQLite.
    let lower = a.id.to_string().to_ascii_lowercase();
    let stored: Vec<String> = laravel::db::table("appointment_participants")
        .select(["participant_id"])
        .pluck("participant_id")
        .await?;
    assert_eq!(stored, vec![lower.clone()]);
    let desks: Vec<String> = laravel::db::table("desks").select(["id"]).pluck("id").await?;
    assert_eq!(desks, vec![lower.clone()]);
    for spelling in [lower.clone(), lower.to_ascii_uppercase()] {
        let named = ModelRef::new("desk", spelling.as_str());
        assert!(
            api.for_appointment(booked.clone()).participants().has(named).await?,
            "{spelling}"
        );
    }
    Ok(())
}
