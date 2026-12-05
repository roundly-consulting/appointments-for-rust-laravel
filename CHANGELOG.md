# Changelog

All notable changes to `appointments-for-rust-laravel` are documented in this file. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## Unreleased

### Added

- The Laravel Rust twin of `appointments-for-laravel`: the booking builder with per-appointment
  time zones stored as UTC, DST-safe recurring series (daily/weekly/monthly, interval, count,
  until, weekdays), conflict prevention under participant row locks, polymorphic participants with
  roles, status transitions and reschedules with events, RFC 5545 ICS export, approval-gated
  bookings synced from the approvals twin (flat, quorum, staged and workflow presets), the
  `appointments:expire-approvals` command, verified-attendance reviews, contacts and geolocation
  venues, model factories and `AppointmentsFake`.
