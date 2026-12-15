//! claude.ai chat review fixes: a reschedule decided on the stored row, and a fake that records
//! what the real actions did.

mod common;

#[cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))]
mod int_keys {
    use std::sync::Mutex;

    use appointments_for_rust_laravel::events::AppointmentRescheduled;
    use appointments_for_rust_laravel::{Appointment, Reschedule, Status, appointments};
    use laravel::event::Event;
    use laravel::testing::prelude::*;
    use laravel::time::Timestamp;
    use package_toolkit_for_rust_laravel::reference::ModelRef;

    use super::common::{self, utc};

    static PREVIOUS: Mutex<Vec<Timestamp>> = Mutex::new(Vec::new());

    async fn remember(event: Event<AppointmentRescheduled>) -> laravel::Result<()> {
        PREVIOUS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(event.previous_starts_at);
        Ok(())
    }

    fn recording() -> Application {
        common::configure()
            .with_events(|events, _| {
                events.listen(remember);
            })
            .create()
    }

    #[laravel::test(app = recording)]
    async fn a_reschedule_of_a_stale_copy_moves_the_stored_row(_app: Application) -> laravel::Result<()> {
        let api = appointments().await?;
        let booking = api
            .schedule("Booking")
            .starting_at("2026-07-01 10:00")
            .lasting(30)
            .create()
            .await?;
        api.for_appointment(booking.clone())
            .reschedule(utc("2026-07-01 11:00"))
            .await?;
        let moved = api
            .for_appointment(booking.clone())
            .reschedule_with(Reschedule::to(utc("2026-07-01 10:00")).prevent_conflicts())
            .await?;
        let stored = Appointment::find(booking.id).await?.expect("stored");
        assert_eq!(stored.starts_at, utc("2026-07-01 10:00"));
        assert_eq!(moved.starts_at, stored.starts_at);
        let previous = PREVIOUS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        assert_eq!(previous, [utc("2026-07-01 10:00"), utc("2026-07-01 11:00")]);
        Ok(())
    }

    #[laravel::test(app = common::create)]
    async fn a_reschedule_keeps_the_stored_duration_not_the_copy(_app: Application) -> laravel::Result<()> {
        let api = appointments().await?;
        let booking = api
            .schedule("Booking")
            .starting_at("2026-07-01 10:00")
            .lasting(30)
            .create()
            .await?;
        api.for_appointment(booking.clone())
            .reschedule_with(Reschedule::to(utc("2026-07-01 10:00")).lasting(60))
            .await?;
        let moved = api
            .for_appointment(booking.clone())
            .reschedule(utc("2026-07-01 12:00"))
            .await?;
        let stored = Appointment::find(booking.id).await?.expect("stored");
        assert_eq!(stored.starts_at, utc("2026-07-01 12:00"));
        assert_eq!(stored.duration_minutes, Some(60));
        assert_eq!(stored.ends_at, Some(utc("2026-07-01 13:00")));
        assert_eq!(moved.ends_at, stored.ends_at);
        Ok(())
    }

    #[laravel::test(app = common::create)]
    async fn the_fake_records_a_transition_from_the_stored_status(app: Application) -> laravel::Result<()> {
        let real = appointments().await?;
        let booking = real
            .schedule("Booking")
            .starting_at("2026-07-01 10:00")
            .create()
            .await?;
        let other = real.schedule("Other").starting_at("2026-07-02 10:00").create().await?;
        real.for_appointment(booking.clone()).confirm().await?;
        real.for_appointment(other.clone()).confirm().await?;
        let fake = common::faked(&app);
        let api = appointments().await?;
        // Stored Confirmed, the copy says Pending: the real action does nothing.
        api.for_appointment(booking.clone()).confirm().await?;
        fake.assert_nothing_transitioned();
        // Stored Confirmed, the copy says Pending: a cancel moves from Confirmed.
        assert_eq!(other.status, Status::Pending);
        api.for_appointment(other).cancel().await?;
        fake.assert_transitioned(|_, to, from| to == Status::Cancelled && from == Status::Confirmed);
        Ok(())
    }

    #[laravel::test(app = common::create)]
    async fn the_fake_records_a_reschedule_from_the_stored_start(app: Application) -> laravel::Result<()> {
        let real = appointments().await?;
        let booking = real
            .schedule("Booking")
            .starting_at("2026-07-01 10:00")
            .create()
            .await?;
        real.for_appointment(booking.clone())
            .reschedule(utc("2026-07-01 11:00"))
            .await?;
        let fake = common::faked(&app);
        appointments()
            .await?
            .for_appointment(booking)
            .reschedule(utc("2026-07-01 12:00"))
            .await?;
        fake.assert_rescheduled(|_, previous| previous == utc("2026-07-01 11:00"));
        Ok(())
    }

    #[laravel::test(app = common::create)]
    async fn the_fake_records_participants_by_their_stored_key(app: Application) -> laravel::Result<()> {
        let user = common::user("Ada").await?;
        let booking = appointments()
            .await?
            .schedule("Booking")
            .starting_at("2026-07-01 10:00")
            .create()
            .await?;
        let fake = common::faked(&app);
        let handle = appointments().await?.for_appointment(booking);
        let spelled = ModelRef::new("user", user.id.to_string());
        handle.participants().add(spelled.clone()).await?;
        fake.assert_participant_added(|_, participant, _| *participant == ModelRef::of(&user));
        handle.participants().remove(spelled).await?;
        fake.assert_participant_removed(|_, participant| *participant == ModelRef::of(&user));
        Ok(())
    }
}
