//! After booking: participants, status transitions, rescheduling, the events and the fake.

// Host models with integer keys: the `uuid-keys` / `ulid-keys` builds run tests/participant_keys.rs.
#![cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))]

mod common;

use std::sync::Arc;

use appointments_for_rust_laravel::events::{
    AppointmentRescheduled, AppointmentStatusChanged, ParticipantCreated, ParticipantDeleted, ParticipantUpdated,
};
use appointments_for_rust_laravel::{
    Appointment, AppointmentData, AppointmentsError, Participant, ParticipantData, ParticipantRole, Recorded,
    RecurrenceRule, Reschedule, Status, appointments,
};
use common::{faked, r, room, user, utc};
use laravel::testing::prelude::*;
use serde_json::{Map, json};

fn create() -> Application {
    common::create()
}

async fn booking(name: &str) -> laravel::Result<Appointment> {
    Ok(appointments()
        .await?
        .schedule(name)
        .starting_at("2026-07-01 10:00")
        .lasting(30)
        .create()
        .await?)
}

#[laravel::test(app = create)]
async fn participants_are_added_listed_and_removed(_app: Application) -> laravel::Result<()> {
    let events = laravel::event::fake()
        .only::<ParticipantCreated>()
        .only::<ParticipantDeleted>()
        .only::<ParticipantUpdated>();
    let (ada, hall) = (user("Ada").await?, room("Hall").await?);
    let appointment = booking("Meeting").await?;
    let participants = appointments()
        .await?
        .for_appointment(appointment.clone())
        .participants();
    let mut meta = Map::new();
    meta.insert("seat".to_owned(), json!(4));
    let row = participants
        .add_as(&r(&ada), Some(ParticipantRole::Organiser), meta)
        .await?;
    assert_eq!(row.meta, Some(json!({"seat": 4})));
    participants.add(r(&hall)).await?;
    events.assert_dispatched_times::<ParticipantCreated>(2);
    let all = participants.all().await?;
    assert_eq!(
        all.iter().map(Participant::participant).collect::<Vec<_>>(),
        vec![r(&ada), r(&hall)]
    );
    assert!(participants.has(r(&ada)).await?);
    assert!(participants.has(&all[1]).await?);

    let duplicate = participants.add(r(&ada)).await.expect_err("a duplicate");
    assert_eq!(
        duplicate.to_string(),
        format!(
            "[user #{}] already takes part in appointment [{}].",
            ada.id, appointment.id
        )
    );

    participants.remove(&all[1]).await?;
    events.assert_dispatched_where::<ParticipantDeleted>(|event| event.participant.trashed());
    assert!(!participants.has(r(&hall)).await?);
    participants.remove(r(&ada)).await?;
    assert!(participants.all().await?.is_empty());
    let missing = participants.remove(r(&ada)).await.expect_err("gone");
    assert_eq!(
        missing.to_string(),
        format!(
            "[user #{}] does not take part in appointment [{}].",
            ada.id, appointment.id
        )
    );

    // A participant removed earlier comes back by restoring its row.
    let back = participants.add(r(&ada)).await?;
    assert_eq!(back.id, all[0].id);
    assert_eq!(back.role, None);
    events.assert_dispatched_where::<ParticipantUpdated>(|event| !event.participant.trashed());

    // A row of another appointment is not this appointment's.
    let other = booking("Other").await?;
    let foreign = appointments()
        .await?
        .for_appointment(other)
        .participants()
        .add(r(&hall))
        .await?;
    let error = participants.remove(&foreign).await.expect_err("not ours");
    assert!(matches!(error, AppointmentsError::ParticipantNotFound { .. }));
    assert!(!participants.has(&foreign).await?);
    Ok(())
}

#[laravel::test(app = create)]
async fn statuses_move_along_the_lifecycle(_app: Application) -> laravel::Result<()> {
    let events = laravel::event::fake().only::<AppointmentStatusChanged>();
    let api = appointments().await?;
    let mut appointment = booking("Lifecycle").await?;
    appointment.confirm().await?;
    assert_eq!(appointment.status, Status::Confirmed);
    events.assert_dispatched_where::<AppointmentStatusChanged>(|event| {
        event.from == Status::Pending && event.to == Status::Confirmed
    });
    let error = appointment.decline().await.expect_err("not from confirmed");
    assert_eq!(
        error.to_string(),
        "Cannot transition appointment status from \"confirmed\" to \"declined\"."
    );
    appointment.transition_to(Status::Confirmed).await?;
    events.assert_dispatched_times::<AppointmentStatusChanged>(1);
    appointment.mark_no_show().await?;
    assert!(appointment.status.is_final());
    assert_eq!(
        Appointment::find(appointment.id).await?.map(|a| a.status),
        Some(Status::NoShow)
    );

    let mut other = booking("Other").await?;
    other.cancel().await?;
    let mut third = booking("Third").await?;
    third.decline().await?;
    let mut fourth = booking("Fourth").await?;
    fourth.confirm().await?;
    fourth.complete().await?;
    assert_eq!(fourth.status, Status::Completed);

    let handle = api.for_appointment(booking("Handle").await?);
    assert_eq!(handle.appointment().status, Status::Pending);
    assert_eq!(handle.confirm().await?.status, Status::Confirmed);
    let handle = api.for_appointment(handle.confirm().await?);
    assert_eq!(handle.mark_no_show().await?.status, Status::NoShow);
    assert_eq!(
        api.for_appointment(booking("D").await?).decline().await?.status,
        Status::Declined
    );
    assert_eq!(
        api.for_appointment(booking("C").await?).cancel().await?.status,
        Status::Cancelled
    );
    let pending = api.for_appointment(booking("P").await?);
    assert!(matches!(
        pending.complete().await,
        Err(AppointmentsError::InvalidTransition { .. })
    ));
    Ok(())
}

#[laravel::test(app = create)]
async fn rescheduling_keeps_or_replaces_the_duration(_app: Application) -> laravel::Result<()> {
    let events = laravel::event::fake().only::<AppointmentRescheduled>();
    let api = appointments().await?;
    let appointment = booking("Moving").await?;
    let moved = api
        .for_appointment(appointment.clone())
        .reschedule(utc("2026-07-02 08:00:30.5"))
        .await?;
    assert_eq!(moved.starts_at, utc("2026-07-02 08:00:30"));
    assert_eq!(moved.ends_at, Some(utc("2026-07-02 08:30:30")));
    events.assert_dispatched_where::<AppointmentRescheduled>(|event| event.previous_starts_at == appointment.starts_at);
    let longer = api
        .for_appointment(moved)
        .reschedule_with(Reschedule::to(utc("2026-07-03 08:00")).lasting(90).prevent_conflicts())
        .await?;
    assert_eq!(longer.duration_minutes, Some(90));
    let stored = Appointment::find(longer.id).await?.expect("stored");
    assert_eq!(stored.ends_at, Some(utc("2026-07-03 09:30")));
    Ok(())
}

#[laravel::test(app = create)]
async fn a_reschedule_checks_participants_that_joined_later(_app: Application) -> laravel::Result<()> {
    let api = appointments().await?;
    let ada = user("Ada").await?;
    api.schedule("Busy")
        .starting_at("2026-07-05 10:00")
        .with_participant(r(&ada))
        .create()
        .await?;
    let stale = booking("Stale").await?;
    api.for_appointment(stale.clone()).participants().add(r(&ada)).await?;
    let error = api
        .for_appointment(stale)
        .reschedule_with(Reschedule::to(utc("2026-07-05 10:15")).prevent_conflicts())
        .await;
    assert!(
        matches!(error, Err(AppointmentsError::SchedulingConflict { .. })),
        "{error:?}"
    );
    // A participant row whose model is gone doesn't block the move.
    let ghost = booking("Ghost").await?;
    laravel::model::create!(Participant {
        appointment_id: ghost.id,
        participant_type: "user",
        participant_id: 9999,
    })
    .await?;
    api.for_appointment(ghost)
        .reschedule_with(Reschedule::to(utc("2026-07-05 10:15")).prevent_conflicts())
        .await?;
    // An add that prevents conflicts reads the appointment's window as stored now.
    let bob = user("Bob").await?;
    api.schedule("Bob busy")
        .starting_at("2026-07-06 10:00")
        .with_participant(r(&bob))
        .create()
        .await?;
    let window = booking("Window").await?;
    api.for_appointment(window.clone())
        .reschedule(utc("2026-07-06 10:10"))
        .await?;
    let error = api
        .for_appointment(window)
        .participants()
        .add_with(ParticipantData::new(r(&bob)), true)
        .await;
    assert!(
        matches!(error, Err(AppointmentsError::SchedulingConflict { .. })),
        "{error:?}"
    );
    Ok(())
}

#[laravel::test(app = create)]
async fn a_trashed_participant_no_longer_blocks_a_reschedule(_app: Application) -> laravel::Result<()> {
    let api = appointments().await?;
    let mut hall = room("Hall").await?;
    api.schedule("Busy")
        .starting_at("2026-07-05 10:00")
        .with_participant(r(&hall))
        .create()
        .await?;
    let moving = api
        .schedule("Moving")
        .starting_at("2026-07-05 12:00")
        .with_participant(r(&hall))
        .create()
        .await?;
    // PHP's `morphTo` hides a soft-deleted participant, so its other bookings no longer clash.
    laravel::model::update!(hall {
        deleted_at: Some(laravel::time::Timestamp::now())
    })
    .await?;
    let moved = api
        .for_appointment(moving)
        .reschedule_with(Reschedule::to(utc("2026-07-05 10:15")).prevent_conflicts())
        .await?;
    assert_eq!(moved.starts_at, utc("2026-07-05 10:15"));
    Ok(())
}

#[laravel::test(app = create)]
async fn the_fake_records_every_write_and_still_performs(app: Application) -> laravel::Result<()> {
    let fake = faked(&app);
    fake.assert_nothing_scheduled();
    fake.assert_nothing_rescheduled();
    fake.assert_nothing_transitioned();
    fake.assert_no_participant_added();
    fake.assert_no_participant_removed();

    let ada = user("Ada").await?;
    let api = appointments().await?;
    let mut appointment = api
        .schedule("Faked")
        .starting_at("2026-07-01 10:00")
        .with_participant(r(&ada))
        .create()
        .await?;
    fake.assert_scheduled(|a| a.name == "Faked");
    fake.assert_no_participant_added();
    assert!(Appointment::find(appointment.id).await?.is_some());

    let series = api
        .create_recurring(
            AppointmentData::new("Series", utc("2026-08-01 10:00")),
            Some(RecurrenceRule::daily().count(2)),
        )
        .await?;
    assert_eq!(series.len(), 2);

    appointment.confirm().await?;
    appointment.confirm().await?;
    fake.assert_transitioned(|a, to, from| {
        a.id == appointment.id && to == Status::Confirmed && from == Status::Pending
    });
    let moved = api
        .for_appointment(appointment.clone())
        .reschedule(utc("2026-07-01 12:00"))
        .await?;
    fake.assert_rescheduled(|a, previous| a.id == moved.id && previous == utc("2026-07-01 10:00"));
    let hall = room("Hall").await?;
    let row = api.for_appointment(moved.clone()).participants().add(r(&hall)).await?;
    fake.assert_participant_added(|a, participant, added| {
        a.id == moved.id && *participant == r(&hall) && added.id == row.id
    });
    api.for_appointment(moved.clone()).participants().remove(&row).await?;
    api.for_appointment(moved.clone())
        .participants()
        .remove(r(&ada))
        .await?;
    fake.assert_participant_removed(|_, participant| *participant == r(&hall));
    fake.assert_participant_removed(|_, participant| *participant == r(&ada));

    let recorded = fake.recorded();
    let transitions = recorded
        .iter()
        .filter(|entry| matches!(entry, Recorded::Transitioned { .. }))
        .count();
    assert_eq!(transitions, 1, "a no-op transition isn't recorded");
    assert_eq!(
        recorded
            .iter()
            .filter(|entry| matches!(entry, Recorded::Scheduled(_)))
            .count(),
        3
    );

    // Reads go through untouched.
    assert!(
        api.is_available(&r(&ada), utc("2026-07-01 12:00"), utc("2026-07-01 13:00"), None)
            .await?
    );
    assert!(
        api.conflicts(&r(&ada), utc("2026-01-01 10:00"), utc("2026-01-01 11:00"), None)
            .await?
            .is_empty()
    );
    assert!(api.ics(&series).await?.contains("SUMMARY:Series"));
    assert!(moved.to_ics().await?.contains("SUMMARY:Faked"));
    assert!(
        api.for_appointment(moved.clone())
            .ics()
            .await?
            .contains("SUMMARY:Faked")
    );
    let start = utc("2026-07-01 10:00").to_zoned_datetime(laravel::time::tz::TimeZone::UTC);
    assert_eq!(api.occurrences(&start, &RecurrenceRule::daily().count(3))?.len(), 3);
    assert!(api.review(&moved, r(&ada)).await.is_ok());
    assert_eq!(api.expire_approvals().await?, 0);
    Ok(())
}

#[test]
#[should_panic(expected = "Expected an appointment to be scheduled matching the filter")]
fn the_fake_fails_when_nothing_matches() {
    appointments_for_rust_laravel::AppointmentsFake::new().assert_scheduled(|_| true);
}

#[test]
#[should_panic(expected = "Expected a participant to be added matching the filter")]
fn the_fake_fails_on_a_missing_addition() {
    let fake = appointments_for_rust_laravel::AppointmentsFake::new();
    fake.assert_participant_added(|_, _, _| true);
}

#[laravel::test(app = create)]
async fn the_fake_fails_on_unexpected_writes(app: Application) -> laravel::Result<()> {
    let fake = faked(&app);
    let appointment = booking("Once").await?;
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| fake.assert_nothing_scheduled()));
    let message = caught
        .expect_err("a failure")
        .downcast::<String>()
        .map_or_else(|_| String::new(), |message| *message);
    assert_eq!(message, "Expected no appointment to be scheduled, but there were 1.");
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        fake.assert_rescheduled(|_, _| true);
    }));
    assert!(caught.is_err());
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        fake.assert_transitioned(|_, _, _| true);
    }));
    assert!(caught.is_err());
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        fake.assert_participant_removed(|_, _| true);
    }));
    assert!(caught.is_err());
    let _ = Arc::new(appointment);
    Ok(())
}
