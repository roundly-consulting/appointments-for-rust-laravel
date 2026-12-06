//! No double booking under concurrency: with conflicts prevented, a booking locks each
//! participant's row before it looks for a clash, in the transaction that writes, so racing
//! bookings of one person serialise and only one gets the slot. A row lock on PostgreSQL and
//! MySQL; SQLite serialises writers (its busy refusals are retried here, as a host would).

// Host models with integer keys: the `uuid-keys` / `ulid-keys` builds run tests/participant_keys.rs.
#![cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))]

mod common;

use std::future::Future;

use appointments_for_rust_laravel::{Appointment, AppointmentsError, ParticipantData, Reschedule, appointments};
use common::{r, user, utc};
use laravel::testing::prelude::*;

/// A real database the tasks share (no per-test transaction): a file on SQLite, a database of
/// its own on PostgreSQL and MySQL.
fn create_shared(name: &str) -> Application {
    let connection = std::env::var("DB_CONNECTION").unwrap_or_else(|_| "sqlite".to_owned());
    let url = if connection == "sqlite" {
        let path = std::env::temp_dir().join(format!("appointments-{name}-{}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&path);
        format!("sqlite://{}?mode=rwc&busy_timeout=5000", path.display())
    } else {
        let url = std::env::var("DATABASE_URL").unwrap_or_default();
        match url.rfind('/') {
            Some(slash) => format!("{}/appointments_{name}", &url[..slash]),
            None => url,
        }
    };
    let mut envs = common::environment(&[("APPOINTMENTS_PREVENT_CONFLICTS", "true")]);
    envs.retain(|(key, _)| key != "DB_CONNECTION" && key != "DATABASE_URL");
    envs.push(("DB_CONNECTION".to_owned(), connection));
    envs.push(("DATABASE_URL".to_owned(), url));
    common::bare(common::provider(), envs)
        .with_migrations(common::fixture_migrations())
        .create()
}

fn create_bookings() -> Application {
    create_shared("bookings")
}

fn create_joins() -> Application {
    create_shared("joins")
}

fn create_moves() -> Application {
    create_shared("moves")
}

/// One write, retried while the database is too busy to take it (SQLite's busy refusal).
async fn retried<T, F, Fut>(write: F) -> Result<T, AppointmentsError>
where
    F: Fn() -> Fut,
    Fut: Future<Output = Result<T, AppointmentsError>>,
{
    let mut attempts = 0;
    loop {
        attempts += 1;
        match write().await {
            Err(AppointmentsError::Framework(_)) if attempts < 200 => tokio::task::yield_now().await,
            outcome => return outcome,
        }
    }
}

/// Spawns `count` racers and counts (succeeded, refused).
async fn race<F, Fut>(count: usize, racer: F) -> laravel::Result<(usize, usize)>
where
    F: Fn(usize) -> Fut,
    Fut: Future<Output = Result<(), AppointmentsError>> + Send + 'static,
{
    let tasks: Vec<_> = (0..count).map(|round| laravel::task::spawn(racer(round))).collect();
    let (mut done, mut refused) = (0, 0);
    for task in tasks {
        match task.await? {
            Ok(()) => done += 1,
            Err(AppointmentsError::SchedulingConflict { .. } | AppointmentsError::DuplicateParticipant { .. }) => {
                refused += 1;
            }
            Err(error) => return Err(error.into()),
        }
    }
    Ok((done, refused))
}

#[laravel::test(app = create_bookings)]
async fn racing_bookings_of_one_person_book_the_slot_once(app: Application) -> laravel::Result<()> {
    app.command("migrate:fresh --force").await.assert_successful();
    let ada = r(&user("Ada").await?);
    let racer = ada.clone();
    let (done, refused) = race(16, move |round| {
        let ada = racer.clone();
        async move {
            retried(|| {
                let ada = ada.clone();
                async move {
                    appointments()
                        .await?
                        .schedule(&format!("Booking {round}"))
                        .starting_at(
                            utc("2026-07-01 10:00")
                                .checked_add(laravel::time::SignedDuration::from_mins(
                                    i64::try_from(round % 4).unwrap_or(0) * 10,
                                ))
                                .unwrap_or(utc("2026-07-01 10:00")),
                        )
                        .lasting(60)
                        .with_participant(ada)
                        .create()
                        .await
                }
            })
            .await
            .map(|_| ())
        }
    })
    .await?;
    assert_eq!((done, refused), (1, 15));
    assert_eq!(Appointment::live().count().await?, 1);
    Ok(())
}

#[laravel::test(app = create_joins)]
async fn racing_joins_add_a_participant_once_and_never_double_book(app: Application) -> laravel::Result<()> {
    app.command("migrate:fresh --force").await.assert_successful();
    let ada = r(&user("Ada").await?);
    let api = appointments().await?;
    let mut slots = Vec::new();
    for index in 0..4 {
        slots.push(
            api.schedule(&format!("Slot {index}"))
                .starting_at("2026-07-01 10:00")
                .lasting(60)
                .create()
                .await?,
        );
    }
    let (racer, rooms) = (ada.clone(), slots.clone());
    let (done, refused) = race(16, move |round| {
        let (ada, slot) = (racer.clone(), rooms[round % 4].clone());
        async move {
            retried(|| {
                let (ada, slot) = (ada.clone(), slot.clone());
                async move {
                    appointments()
                        .await?
                        .for_appointment(slot)
                        .participants()
                        .add_with(ParticipantData::new(ada), true)
                        .await
                }
            })
            .await
            .map(|_| ())
        }
    })
    .await?;
    // Four overlapping slots: ada joins exactly one of them.
    assert_eq!((done, refused), (1, 15));
    assert_eq!(appointments_for_rust_laravel::Participant::query().count().await?, 1);
    Ok(())
}

#[laravel::test(app = create_moves)]
async fn racing_reschedules_into_one_slot_move_one_appointment(app: Application) -> laravel::Result<()> {
    app.command("migrate:fresh --force").await.assert_successful();
    let ada = r(&user("Ada").await?);
    let api = appointments().await?;
    let mut bookings = Vec::new();
    for day in 2..10 {
        bookings.push(
            api.schedule(&format!("Day {day}"))
                .starting_at(format!("2026-07-{day:02} 10:00"))
                .lasting(60)
                .with_participant(ada.clone())
                .create()
                .await?,
        );
    }
    let (done, refused) = race(8, move |round| {
        let booking = bookings[round].clone();
        async move {
            retried(|| {
                let booking = booking.clone();
                async move {
                    appointments()
                        .await?
                        .for_appointment(booking)
                        .reschedule_with(Reschedule::to(utc("2026-07-01 10:00")))
                        .await
                }
            })
            .await
            .map(|_| ())
        }
    })
    .await?;
    assert_eq!((done, refused), (1, 7));
    let target = Appointment::live()
        .filter(Appointment::starts_at.eq(utc("2026-07-01 10:00")))
        .count()
        .await?;
    assert_eq!(target, 1);
    Ok(())
}
