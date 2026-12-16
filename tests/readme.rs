//! The README's usage example, run as written.

// Host models with integer keys: the `uuid-keys` / `ulid-keys` builds run tests/participant_keys.rs.
#![cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))]
#![allow(missing_docs)]

mod common;

use appointments_for_rust_laravel::{
    AppointmentsServiceProvider, HasAppointments, ParticipantData, RecurrenceRule, SoftDeletable, Status, appointments,
};
use approvals_for_rust_laravel::ApprovalsServiceProvider;
use contacts_for_rust_laravel::ContactsServiceProvider;
use laravel::model::{create, model};
use laravel::testing::prelude::*;
use media_library_for_rust_laravel::MediaLibraryServiceProvider;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use reviews_for_rust_laravel::{Review, ReviewsServiceProvider};

#[model(table = "users")]
pub struct User {
    pub id: i64,
    #[default]
    pub name: String,
}

impl SoftDeletable for User {}
impl HasAppointments for User {}

fn create() -> Application {
    Application::configure()
        .for_testing(common::DIR)
        .with_providers(|providers| {
            providers.add(MediaLibraryServiceProvider::default().model::<Review>());
            providers.add(ReviewsServiceProvider::new());
            providers.add(ContactsServiceProvider);
            providers.add(ApprovalsServiceProvider::new());
            providers.add(AppointmentsServiceProvider::new().participant::<User>());
        })
        .with_envs(common::environment(&[]))
        .with_migrations(common::fixture_migrations())
        .refresh_database()
        .create()
}

#[laravel::test(app = create)]
async fn the_readme_example_runs(app: Application) -> laravel::Result<()> {
    app.travel_to(common::utc("2026-06-15 10:00"));
    let ada = create!(User { name: "Ada" }).await?;
    let tomorrow = common::utc("2026-07-02 07:00");

    // 09:00 in Bratislava, stored as 07:00 UTC; refused if Ada is already booked then.
    let kickoff = appointments()
        .await?
        .schedule("Kickoff")
        .starting_at_in("2026-07-01 09:00", "Europe/Bratislava")
        .lasting(45)
        .with_participant(ModelRef::of(&ada))
        .prevent_conflicts(true)
        .create()
        .await?;

    // A weekly series stays at 09:00 local across the switch to winter time.
    let standups = appointments()
        .await?
        .schedule("Standup")
        .starting_at_in("2026-10-19 09:00", "Europe/Bratislava")
        .lasting(15)
        .recurring(RecurrenceRule::weekly().count(3))
        .create_recurring()
        .await?;

    // Move it, confirm it, and hand it to a calendar.
    let kickoff = appointments()
        .await?
        .for_appointment(kickoff)
        .reschedule(tomorrow)
        .await?;
    let kickoff = appointments().await?.for_appointment(kickoff).confirm().await?;
    let ics = kickoff.to_ics().await?;

    assert_eq!(kickoff.starts_at, tomorrow);
    assert_eq!(kickoff.status, Status::Confirmed);
    assert!(ics.contains("DTSTART:20260702T070000Z"), "{ics}");
    assert_eq!(standups.len(), 3);
    assert!(
        standups
            .iter()
            .all(|standup| standup.starts_at_local().strftime("%H:%M").to_string() == "09:00")
    );
    let clash = appointments()
        .await?
        .schedule("Clash")
        .starting_at(tomorrow)
        .with_participant(ParticipantData::new(ModelRef::of(&ada)))
        .prevent_conflicts(true)
        .create()
        .await;
    assert!(clash.is_err());
    Ok(())
}
