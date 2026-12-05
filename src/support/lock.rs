//! Makes "is this participant free?" and "book it" one step (the PHP twin's `SchedulingLock`).
//!
//! Every booking write runs in one transaction on the appointments connection. With conflict
//! prevention on, the same transaction first locks each participant's row (and, when an existing
//! appointment changes, the appointment's) and only then looks for a clash, so two bookings for
//! the same person serialize: the second one's conflict query sees the first one's committed
//! rows. Locks are taken in one order (the appointment, then participants sorted by
//! `type|key`), so two bookings sharing participants can't deadlock. SQLite has no row locks; it
//! serializes writers instead.

use std::collections::BTreeMap;

use laravel::db::{self, AnyConnection};
use laravel::model::Model;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::config::AppointmentsConfig;
use crate::error::{AppointmentsError, Result, framework};
use crate::models::Appointment;
use crate::support::hosts::registry;
use crate::support::keys;

/// Whether a write must refuse a clash: asked for on the call, or `APPOINTMENTS_PREVENT_CONFLICTS`.
pub(crate) fn preventing(requested: bool) -> bool {
    requested || AppointmentsConfig::current().prevent_conflicts
}

fn connection(name: Option<&str>) -> Result<AnyConnection> {
    Ok(match name {
        Some(name) => db::connection(name)?,
        None => db::default_connection()?,
    })
}

/// Runs `work` in one transaction on the appointments connection. A participant stored on
/// another connection gets a transaction of its own around that one, so its row lock holds until
/// the appointment write has committed.
pub(crate) async fn transaction<T>(participants: &[ModelRef], work: impl AsyncFnOnce() -> Result<T>) -> Result<T> {
    let main = connection(<Appointment as Model>::META.connection)?;
    let models = registry().await;
    let mut others = BTreeMap::new();
    for participant in participants {
        let Some(name) = models.connection(&participant.kind) else {
            continue;
        };
        let other = connection(Some(name))?;
        if other.name() != main.name() {
            others.insert(other.name().to_owned(), other);
        }
    }
    let others: Vec<AnyConnection> = others.into_values().collect();
    nest(&others, &main, work).await
}

async fn nest<T>(others: &[AnyConnection], main: &AnyConnection, work: impl AsyncFnOnce() -> Result<T>) -> Result<T> {
    match others.split_last() {
        None => main
            .transaction(async move |_tx| work().await.map_err(framework))
            .await
            .map_err(AppointmentsError::lift),
        Some((outer, rest)) => outer
            .transaction(async move |_tx| Box::pin(nest(rest, main, work)).await.map_err(framework))
            .await
            .map_err(AppointmentsError::lift),
    }
}

/// Locks `appointment`'s row for the rest of the transaction and returns it as stored now: a
/// concurrent reschedule may have moved it since the caller loaded it.
pub(crate) async fn lock_appointment(appointment: &Appointment) -> Result<Appointment> {
    Ok(Appointment::query()
        .filter(Appointment::id.eq(appointment.id))
        .lock_for_update()
        .first_or_fail()
        .await?)
}

/// Locks each participant's own row for the rest of the transaction, in a stable order.
pub(crate) async fn lock_participants(participants: &[ModelRef]) -> Result<()> {
    let mut ordered = BTreeMap::new();
    for participant in participants {
        let participant = keys::normalised(participant)?;
        ordered.insert(format!("{}|{}", participant.kind, participant.id), participant);
    }
    let models = registry().await;
    for participant in ordered.values() {
        models.lock(participant).await?;
    }
    Ok(())
}
