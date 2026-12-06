//! The settings the application refuses to boot with, and the migrations switch.

mod common;

use appointments_for_rust_laravel::keys::KEY_TYPE;
use appointments_for_rust_laravel::{AppointmentsConfig, AppointmentsError};

#[laravel::test]
async fn the_defaults_boot() {
    common::create().boot().await.unwrap_or_else(|error| panic!("{error}"));
}

#[laravel::test]
async fn blank_values_mean_the_defaults() {
    // A blank key type is `bigint`, the default build's.
    let key_type = if KEY_TYPE == "bigint" { " " } else { KEY_TYPE };
    let app = common::create_with(&[
        ("APPOINTMENTS_KEY_TYPE", key_type),
        ("APPOINTMENTS_TIMEZONE", ""),
        ("APPOINTMENTS_DEFAULT_DURATION_MINUTES", ""),
        ("APPOINTMENTS_RECURRENCE_MAX_OCCURRENCES", " "),
    ]);
    app.boot().await.unwrap_or_else(|error| panic!("{error}"));
    let config = AppointmentsConfig::default();
    assert_eq!(config.default_duration().ok(), Some(60));
    assert_eq!(config.max_occurrences().ok(), Some(365));
    assert_eq!(config.default_timezone().ok().as_deref(), Some("UTC"));
}

#[laravel::test]
async fn an_invalid_setting_stops_the_boot() {
    let other_key_types: Vec<&str> = ["bigint", "uuid", "ulid", "string"]
        .into_iter()
        .filter(|key_type| *key_type != KEY_TYPE)
        .collect();
    for key_type in other_key_types {
        let booted = common::create_with(&[("APPOINTMENTS_KEY_TYPE", key_type)]).boot().await;
        assert!(booted.is_err(), "APPOINTMENTS_KEY_TYPE={key_type} booted");
    }
    let upper = format!(" {} ", KEY_TYPE.to_ascii_uppercase());
    let booted = common::create_with(&[("APPOINTMENTS_KEY_TYPE", upper.as_str())])
        .boot()
        .await;
    assert!(booted.is_ok(), "the build's key type in upper case");
    for (key, value) in [
        ("APPOINTMENTS_TIMEZONE", "Mars/Base"),
        ("APPOINTMENTS_DEFAULT_DURATION_MINUTES", "0"),
        ("APPOINTMENTS_DEFAULT_DURATION_MINUTES", "525601"),
        ("APPOINTMENTS_DEFAULT_DURATION_MINUTES", "1.5"),
        ("APPOINTMENTS_DEFAULT_DURATION_MINUTES", "abc"),
        ("APPOINTMENTS_DEFAULT_DURATION_MINUTES", "-"),
        ("APPOINTMENTS_RECURRENCE_MAX_OCCURRENCES", "0"),
        ("APPOINTMENTS_RECURRENCE_MAX_OCCURRENCES", "100001"),
    ] {
        let booted = common::create_with(&[(key, value)]).boot().await;
        assert!(booted.is_err(), "{key}={value} booted");
    }
}

#[test]
fn the_checks_name_the_key_and_the_range() {
    let config = AppointmentsConfig {
        default_duration_minutes: "+30".to_owned(),
        key_type: KEY_TYPE.to_owned(),
        ..AppointmentsConfig::default()
    };
    assert_eq!(config.default_duration().ok(), Some(30));
    let config = AppointmentsConfig {
        recurrence_max_occurrences: "0".to_owned(),
        key_type: KEY_TYPE.to_owned(),
        ..AppointmentsConfig::default()
    };
    let error = AppointmentsError::from(config.validate().expect_err("out of range"));
    assert!(
        error.to_string().contains("appointments.recurrence.max_occurrences"),
        "{error}"
    );
    assert!(error.to_string().contains("1 to 100000"), "{error}");
    let config = AppointmentsConfig {
        timezone: "Mars/Base".to_owned(),
        key_type: KEY_TYPE.to_owned(),
        ..AppointmentsConfig::default()
    };
    assert!(config.default_timezone().is_err());
}

#[laravel::test]
async fn the_migrations_can_be_left_to_the_host() {
    let app = common::configure_with(common::provider(), &[("APPOINTMENTS_RUN_MIGRATIONS", "false")]).create();
    app.boot().await.unwrap_or_else(|error| panic!("{error}"));
    let exists = app
        .scope(async || {
            laravel::db::default_connection()?
                .schema()
                .has_table("appointments")
                .await
        })
        .await;
    assert!(!exists.unwrap_or(true));
}
