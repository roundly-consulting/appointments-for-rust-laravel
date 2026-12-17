<!-- roundly-hero:start -->
<p align="center">
  <a href="https://roundly-consulting.com/open-source/docs/appointments-for-rust-laravel?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=appointments-for-rust-laravel">
    <img src="https://raw.githubusercontent.com/roundly-consulting/appointments-for-rust-laravel/main/art/hero.png" alt="Appointments for Rust Laravel — Roundly open source" width="100%">
  </a>
</p>
<!-- roundly-hero:end -->

<!-- roundly-badges:start -->
<p align="center">
  <a href="https://crates.io/crates/appointments-for-rust-laravel"><img src="https://img.shields.io/crates/v/appointments-for-rust-laravel?style=flat-square&label=release" alt="Latest release"></a>
  <a href="https://docs.rs/appointments-for-rust-laravel"><img src="https://img.shields.io/docsrs/appointments-for-rust-laravel?style=flat-square&label=docs.rs" alt="docs.rs"></a>
  <a href="https://github.com/roundly-consulting/appointments-for-rust-laravel/actions/workflows/run-tests.yml"><img src="https://img.shields.io/github/actions/workflow/status/roundly-consulting/appointments-for-rust-laravel/run-tests.yml?branch=main&style=flat-square&label=tests" alt="Tests"></a>
  <a href="https://github.com/roundly-consulting/appointments-for-rust-laravel/actions/workflows/lint.yml"><img src="https://img.shields.io/github/actions/workflow/status/roundly-consulting/appointments-for-rust-laravel/lint.yml?branch=main&style=flat-square&label=lint" alt="Lint"></a>
  <a href="https://donate.stripe.com/dRmeVe8FX5PF1Qd9pXcEw00"><img src="https://img.shields.io/badge/donate-support%20our%20open%20source-F24E29?style=flat-square&logo=stripe&logoColor=white" alt="Donate"></a>
  <a href="https://www.patreon.com/cw/roundly"><img src="https://img.shields.io/badge/patreon-become%20a%20patron-F96854?style=flat-square&logo=patreon&logoColor=white" alt="Patreon"></a>
  <a href="https://roundly-consulting.com/support-us?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=appointments-for-rust-laravel#crypto"><img src="https://img.shields.io/badge/crypto-BTC%20%C2%B7%20ETH%20%C2%B7%20BNB%20%C2%B7%20SOL-F7931A?style=flat-square&logo=bitcoin&logoColor=white" alt="Crypto"></a>
</p>
<!-- roundly-badges:end -->

# Appointments for Rust Laravel

Bookings for Laravel Rust models: a fluent builder, per-appointment time zones stored as UTC,
recurring series that keep their local time across daylight saving, conflict prevention that holds
under concurrent bookings, any model as a participant, ICS export, approval-gated bookings and
verified-attendance reviews.

## Installation

Requires Rust 1.99 and Laravel Rust 0.4.

```bash
cargo add appointments-for-rust-laravel
cargo add approvals-for-rust-laravel
cargo add contacts-for-rust-laravel
cargo add reviews-for-rust-laravel
cargo add media-library-for-rust-laravel
```

Your code registers the companion crates' providers; `ModelRef`, `SoftDeletable`, `async_trait` and
the enums' `Helpers` are re-exported (`appointments_for_rust_laravel::ModelRef`). Participants with UUID or
ULID keys: enable the crate's `uuid-keys` or `ulid-keys` feature in your `Cargo.toml`.
The crate's `sqlite`, `postgres` and `mysql` features are for standalone builds, tests and docs.rs
only: the host's own `laravel-rust` driver feature (`database-sqlite`, `database-postgres` or
`database-mysql`) completes the build.

## Usage

Mark the models that take part, register the providers, then book:

```rust
use appointments_for_rust_laravel::{AppointmentsServiceProvider, HasAppointments, RecurrenceRule, appointments};
use appointments_for_rust_laravel::{ModelRef, SoftDeletable};

impl SoftDeletable for User {} // or `const DELETED_AT` for a soft-deleted model
impl HasAppointments for User {}

Application::configure().with_providers(|providers| {
    providers.add(MediaLibraryServiceProvider::default().model::<Review>());
    providers.add(ReviewsServiceProvider::new());
    providers.add(ContactsServiceProvider);
    providers.add(ApprovalsServiceProvider::new());
    providers.add(AppointmentsServiceProvider::new().participant::<User>());
});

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
let kickoff = appointments().await?.for_appointment(kickoff).reschedule(tomorrow).await?;
let kickoff = appointments().await?.for_appointment(kickoff).confirm().await?;
let ics = kickoff.to_ics().await?;
```

<!-- roundly-docs:start -->
## Documentation

The full documentation (configuration, every feature and its API, and testing) lives on our
website: **[roundly-consulting.com/open-source/docs/appointments-for-rust-laravel](https://roundly-consulting.com/open-source/docs/appointments-for-rust-laravel?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=appointments-for-rust-laravel)**

Release notes are in [CHANGELOG.md](CHANGELOG.md). To contribute, see the
[contributing guide](https://github.com/roundly-consulting/.github/blob/main/CONTRIBUTING.md).
<!-- roundly-docs:end -->

<!-- roundly-support:start -->
## Support our work

This crate is free and open source, built and maintained by
[Roundly Consulting](https://roundly-consulting.com/open-source?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=appointments-for-rust-laravel).
If it saves you time, please consider supporting our open-source work — a one-time donation, a
monthly pledge on Patreon or a crypto donation helps fund maintenance, new features and new
packages.

<a href="https://donate.stripe.com/dRmeVe8FX5PF1Qd9pXcEw00"><img src="https://img.shields.io/badge/Donate-Support%20Roundly%20open%20source-F24E29?style=for-the-badge&logo=stripe&logoColor=white" alt="Donate to Roundly open source"></a>
<a href="https://www.patreon.com/cw/roundly"><img src="https://img.shields.io/badge/Patreon-Become%20a%20patron-F96854?style=for-the-badge&logo=patreon&logoColor=white" alt="Become a patron on Patreon"></a>
<a href="https://roundly-consulting.com/support-us?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=appointments-for-rust-laravel#crypto"><img src="https://img.shields.io/badge/Crypto-BTC%20%C2%B7%20ETH%20%C2%B7%20BNB%20%C2%B7%20SOL-F7931A?style=for-the-badge&logo=bitcoin&logoColor=white" alt="Donate crypto: BTC, ETH, BNB or SOL"></a>
<!-- roundly-support:end -->

## License

The MIT License (MIT). See [LICENSE.md](LICENSE.md).
