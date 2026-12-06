//! Review fixes: recurrences past every calendar, durations past a year, transitions decided on
//! the stored row, and listeners failing after a booking committed.

mod common;

use appointments_for_rust_laravel::events::AppointmentCreated;
use appointments_for_rust_laravel::{
    Appointment, AppointmentData, AppointmentsError, RecurrenceRule, Reschedule, Status, appointments,
};
use common::utc;
use laravel::event::Event;
use laravel::testing::prelude::*;

fn create() -> Application {
    common::create()
}

#[laravel::test(app = create)]
async fn a_huge_recurrence_interval_ends_the_series_without_a_panic(_app: Application) -> laravel::Result<()> {
    let api = appointments().await?;
    let start = utc("2026-07-01 10:00").to_zoned_datetime(laravel::time::tz::TimeZone::UTC);
    for rule in [
        RecurrenceRule::daily().interval(8_000_000).count(2),
        RecurrenceRule::weekly().interval(1_100_000).count(2),
        RecurrenceRule::monthly().interval(240_000).count(2),
        RecurrenceRule::daily().interval(i64::MAX).count(3),
    ] {
        let occurrences = api.occurrences(&start, &rule)?;
        assert_eq!(occurrences.len(), 1, "{rule:?}");
    }
    Ok(())
}

fn too_long(result: Result<impl std::fmt::Debug, AppointmentsError>, minutes: i64) {
    match result {
        Err(AppointmentsError::DurationTooLong { minutes: given }) => assert_eq!(given, minutes),
        other => panic!("expected DurationTooLong({minutes}), got {other:?}"),
    }
}

#[laravel::test(app = create)]
async fn a_duration_past_a_year_is_refused_not_collapsed(_app: Application) -> laravel::Result<()> {
    let api = appointments().await?;
    too_long(
        api.schedule("Long")
            .starting_at("2026-07-01 09:00")
            .lasting(525_601)
            .create()
            .await,
        525_601,
    );
    let mut data = AppointmentData::new("Long", utc("2026-07-01 09:00"));
    data.duration_minutes = Some(i64::MAX);
    too_long(api.create(data).await, i64::MAX);
    let short = api
        .schedule("Short")
        .starting_at("2026-07-01 09:00")
        .lasting(30)
        .create()
        .await?;
    too_long(
        api.for_appointment(short)
            .reschedule_with(Reschedule::to(utc("2026-07-02 09:00")).lasting(i64::MAX))
            .await,
        i64::MAX,
    );
    assert_eq!(Appointment::query().count().await?, 1);
    Ok(())
}

#[laravel::test(app = create)]
async fn a_transition_is_decided_on_the_stored_status(_app: Application) -> laravel::Result<()> {
    let api = appointments().await?;
    let booking = api.schedule("Booking").starting_at("2026-07-01 09:00").create().await?;
    let stale = booking.clone();
    api.for_appointment(booking.clone()).cancel().await?;
    let confirmed = api.for_appointment(stale).confirm().await;
    assert!(
        matches!(
            confirmed,
            Err(AppointmentsError::InvalidTransition {
                from: Status::Cancelled,
                to: Status::Confirmed
            })
        ),
        "{confirmed:?}"
    );
    let stored = Appointment::find(booking.id).await?.expect("stored");
    assert_eq!(stored.status, Status::Cancelled);
    Ok(())
}

async fn host_listener_fails(_event: Event<AppointmentCreated>) -> laravel::Result<()> {
    Err(laravel::Error::msg("host listener failed"))
}

fn failing_host_listener() -> Application {
    common::configure()
        .with_events(|events, _| {
            events.listen(host_listener_fails);
        })
        .create()
}

#[laravel::test(app = failing_host_listener)]
async fn a_listener_failing_after_the_commit_never_fails_a_stored_booking(_app: Application) -> laravel::Result<()> {
    let api = appointments().await?;
    let booking = api.schedule("Booking").starting_at("2026-07-01 09:00").create().await?;
    assert_eq!(booking.name, "Booking");
    assert_eq!(Appointment::query().count().await?, 1);
    let moved = api.for_appointment(booking).reschedule(utc("2026-07-02 09:00")).await?;
    assert_eq!(moved.starts_at, utc("2026-07-02 09:00"));
    Ok(())
}

#[tokio::test]
async fn outside_an_application_the_api_is_an_error_not_a_panic() {
    let error = appointments().await.err().unwrap_or_else(|| panic!("resolved"));
    assert!(
        error.to_string().contains("needs a running Laravel Rust application"),
        "{error}"
    );
    let manager = appointments_for_rust_laravel::AppointmentsManager;
    let created = appointments_for_rust_laravel::AppointmentsApi::create(
        &manager,
        AppointmentData::new("X", utc("2026-07-01 10:00")),
    )
    .await;
    let error = created.err().unwrap_or_else(|| panic!("created"));
    assert!(
        error.to_string().contains("needs a running Laravel Rust application"),
        "{error}"
    );
}
