# Changelog

All notable changes to `appointments-for-rust-laravel` are documented in this file. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## 0.2.0 - 2026-12-17

### Changed

- Builds on Laravel Rust 0.4 (`laravel-rust = "0.4"`) and the 0.2 roundly crates.
- **Breaking:** with `ulid-keys`, `ParticipantKey` is the framework's `laravel::str::Ulid` (lower case, as
  PHP's `HasUlids` stores it) instead of the toolkit's removed `LowerUlid`. Keys still read all lower or
  all upper case; mixed case is still refused.

## 0.1.0 - 2026-12-16

### Added

- The Laravel Rust twin of `appointments-for-laravel`: the booking builder with per-appointment
  time zones stored as UTC, DST-safe recurring series (daily/weekly/monthly, interval, count,
  until, weekdays), conflict prevention under participant row locks, polymorphic participants with
  roles, status transitions and reschedules with events, RFC 5545 ICS export, approval-gated
  bookings synced from the approvals twin (flat, quorum, staged and workflow presets), the
  `appointments:expire-approvals` command, verified-attendance reviews, contacts and geolocation
  venues, model factories and `AppointmentsFake`.
- UUID and ULID participant keys (PHP `appointments.key_type`): the `uuid-keys` / `ulid-keys`
  features store `participant_id` as a `uuid` / `char(26)` column; `APPOINTMENTS_KEY_TYPE` must
  name the build's type.
- `ModelRef`, `RefKey`, `async_trait` and the enums' `Helpers` are re-exported, so hosts add neither
  the toolkit nor the enums crate.
- CI runs the doctests, and the UUID/ULID builds on SQLite and PostgreSQL.

### Changed

- `UnregisteredParticipant` answers 500, not 422: it is a host setup error, so the framework reports
  it and its message (Rust code) never reaches the client.
- The empty migration `0004_store_appointment_instants_as_datetime` mirrors the PHP twin's (MySQL
  `TIMESTAMP` → `DATETIME`; this crate's columns are `datetime` there already), so both twins list
  the same steps. `instants.mysql.json` pins the instant column types on the MySQL leg.
- `appointments()` returns an error outside a running application, and so do the manager's database
  calls, instead of answering with a manager that panics on its first query.
- Participant keys are read only in their canonical form: `"05"`, `"+5"` and `" 5"` are refused
  with `UnsupportedKey` (PHP compares the keys as strings).
- Builds on Laravel Rust 0.3 (`laravel-rust = "0.3"`); migrations take 0.3's `Transaction`.
- With `ulid-keys`, `ParticipantKey` is the toolkit's `LowerUlid`: participant keys are bound and
  stored lower case, as PHP's `HasUlids` writes them, so rows the PHP twin wrote match on PostgreSQL
  and SQLite. A ULID-keyed host model's key field is a `LowerUlid` now. A ULID reads in lower or upper
  case (mixed case is still `UnsupportedKey`).
- `HasAppointments` requires the toolkit's `SoftDeletable` (re-exported): every participant model adds
  `impl SoftDeletable for User {}`, or `const DELETED_AT` for a soft-deleted one. A trashed participant
  is gone, as PHP's `morphTo` finds nothing for it: the ICS export leaves it out and a reschedule no
  longer checks its other bookings. The booking lock still takes its row (PHP locks without scopes).

### Fixed

- A reschedule is decided on the appointment as stored, locked: a stale copy no longer leaves the
  row unmoved (or with the copy's duration) and `AppointmentRescheduled` carries the stored previous
  start. `AppointmentsFake` records reschedules and transitions from the stored row too.
