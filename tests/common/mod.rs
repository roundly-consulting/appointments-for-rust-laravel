//! Host fixtures with the PHP contract scenario's morph names (`user`) and a second participant
//! type (`room`), and the test application: the media library (reviews registered), reviews,
//! addresses, connections, contacts, approvals and appointments.

#![allow(dead_code, missing_docs)]

use std::sync::{Arc, LazyLock, Mutex};

use addresses_for_rust_laravel::AddressesServiceProvider;
use appointments_for_rust_laravel::{
    Appointment, AppointmentsApi, AppointmentsFake, AppointmentsServiceProvider, HasAppointments,
};
use approvals_for_rust_laravel::{ApprovalsServiceProvider, GivesApprovals};
use connections_for_rust_laravel::ConnectionsServiceProvider;
use contacts_for_rust_laravel::{ContactsServiceProvider, HasContacts};
use laravel::foundation::ApplicationBuilder;
use laravel::model::{create, model};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use media_library_for_rust_laravel::MediaLibraryServiceProvider;
use package_toolkit_for_rust_laravel::database::SoftDeletable;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use reviews_for_rust_laravel::{Review, ReviewsServiceProvider};
use serde_json::Value;

laravel::db::migrations!(pub fn fixture_migrations = "tests/migrations");

pub const DIR: &str = env!("CARGO_MANIFEST_DIR");

#[model(morph = "user")]
pub struct User {
    pub id: i64,
    #[default]
    pub name: String,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

#[cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))]
impl HasAppointments for User {
    fn appointment_display_name(&self) -> Option<String> {
        Some(self.name.clone())
    }
}

impl HasContacts for User {}

impl GivesApprovals for User {}

impl SoftDeletable for User {}

#[model(morph = "room")]
pub struct Room {
    pub id: i64,
    #[default]
    pub name: String,
    pub deleted_at: Option<Timestamp>,
}

/// Rooms are soft-deleted (PHP `SoftDeletes`): a trashed one is gone for the package.
impl SoftDeletable for Room {
    const DELETED_AT: Option<&'static str> = Some("deleted_at");
}

#[cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))]
impl HasAppointments for Room {}

/// A participant keyed by UUID / ULID (the `uuid-keys` / `ulid-keys` builds).
#[cfg(any(feature = "uuid-keys", feature = "ulid-keys"))]
#[model(morph = "desk")]
pub struct Desk {
    pub id: appointments_for_rust_laravel::keys::ParticipantKey,
    #[default]
    pub name: String,
}

#[cfg(any(feature = "uuid-keys", feature = "ulid-keys"))]
impl SoftDeletable for Desk {}

#[cfg(any(feature = "uuid-keys", feature = "ulid-keys"))]
impl HasAppointments for Desk {
    fn appointment_display_name(&self) -> Option<String> {
        Some(self.name.clone())
    }
}

pub fn on_sqlite() -> bool {
    std::env::var("DB_CONNECTION").map_or(true, |connection| connection == "sqlite")
}

/// The appointments provider with `User` and `Room` registered (`Desk` in the key builds).
pub fn provider() -> AppointmentsServiceProvider {
    // Integer-keyed hosts in the default build; the UUID / ULID builds book `Desk`s.
    #[cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))]
    let provider = AppointmentsServiceProvider::new()
        .participant::<User>()
        .participant::<Room>();
    #[cfg(any(feature = "uuid-keys", feature = "ulid-keys"))]
    let provider = AppointmentsServiceProvider::new().participant::<Desk>();
    provider
}

/// The database (in-memory SQLite unless the CI leg says otherwise), the `sync` queue, and `envs`.
pub fn environment(envs: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut all = vec![
        (
            "DB_CONNECTION".to_owned(),
            std::env::var("DB_CONNECTION").unwrap_or_else(|_| "sqlite".to_owned()),
        ),
        (
            "DATABASE_URL".to_owned(),
            std::env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite::memory:".to_owned()),
        ),
        ("QUEUE_CONNECTION".to_owned(), "sync".to_owned()),
        // The participant key type of this build (bigint, or uuid / ulid with the key features).
        (
            "APPOINTMENTS_KEY_TYPE".to_owned(),
            appointments_for_rust_laravel::keys::KEY_TYPE.to_owned(),
        ),
        ("REVIEWS_PHOTOS_ENABLED".to_owned(), "false".to_owned()),
    ];
    all.extend(envs.iter().map(|(key, value)| ((*key).to_owned(), (*value).to_owned())));
    all
}

/// The test application with `provider` and extra environment.
pub fn configure_with(provider: AppointmentsServiceProvider, envs: &[(&str, &str)]) -> ApplicationBuilder {
    bare(provider, environment(envs))
        .with_migrations(fixture_migrations())
        .refresh_database()
}

/// The providers alone, on the given environment (no per-test database).
pub fn bare(provider: AppointmentsServiceProvider, envs: Vec<(String, String)>) -> ApplicationBuilder {
    testing_for_rust_laravel::app::configure(DIR, MediaLibraryServiceProvider::default().model::<Review>())
        .with_providers(|providers| {
            providers.add(ReviewsServiceProvider::new());
            providers.add(AddressesServiceProvider);
            providers.add(ConnectionsServiceProvider);
            providers.add(ContactsServiceProvider);
            providers.add(
                ApprovalsServiceProvider::new()
                    .approver::<User>()
                    .approvable::<Appointment>(),
            );
            providers.add(provider);
        })
        .with_envs(envs)
}

pub fn configure() -> ApplicationBuilder {
    configure_with(provider(), &[])
}

pub fn create() -> Application {
    configure().create()
}

/// Settings for one test, as `APPOINTMENTS_*` env pairs.
pub fn create_with(envs: &[(&str, &str)]) -> Application {
    configure_with(provider(), envs).create()
}

pub fn r<M: laravel::model::Model<Key = i64>>(model: &M) -> ModelRef {
    ModelRef::new(M::META.morph, *M::META.key.get(model))
}

pub async fn user(name: &str) -> laravel::Result<User> {
    create!(User { name: name.to_owned() }).await
}

pub async fn room(name: &str) -> laravel::Result<Room> {
    create!(Room { name: name.to_owned() }).await
}

pub fn faked(app: &Application) -> Arc<AppointmentsFake> {
    let fake = Arc::new(AppointmentsFake::default());
    app.swap_as(Arc::clone(&fake) as Arc<dyn AppointmentsApi>);
    fake
}

/// An instant from `YYYY-MM-DD HH:MM[:SS]` in UTC.
pub fn utc(text: &str) -> Timestamp {
    let text = if text.len() == 16 {
        format!("{text}:00")
    } else {
        text.to_owned()
    };
    format!("{}Z", text.replace(' ', "T")).parse().expect("an instant")
}

/// `Y-m-d H:i:s` in UTC, as the PHP fixtures stamp instants.
pub fn stamp(moment: Timestamp) -> String {
    moment.strftime("%Y-%m-%d %H:%M:%S").to_string()
}

/// JSON as PHP's `JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE` writes it
/// (four spaces), with the trailing newline.
pub fn php_json(value: &Value) -> String {
    let mut out = Vec::new();
    let formatter = serde_json::ser::PrettyFormatter::with_indent(b"    ");
    let mut serializer = serde_json::Serializer::with_formatter(&mut out, formatter);
    serde::Serialize::serialize(value, &mut serializer).expect("serializes");
    String::from_utf8(out).expect("utf-8") + "\n"
}

/// The events the recording application dispatched, in order (one recording test per binary).
pub static EVENTS: LazyLock<Mutex<Vec<Value>>> = LazyLock::new(Mutex::default);

pub fn push(value: Value) {
    if let Ok(mut events) = EVENTS.lock() {
        events.push(value);
    }
}
