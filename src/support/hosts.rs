//! The participant models registered with the provider: the rows a booking locks, the
//! connection they live on, and the display name the ICS export gives them.

use std::collections::BTreeMap;
use std::pin::Pin;
use std::sync::{Arc, RwLock};

use laravel::db::col;
use package_toolkit_for_rust_laravel::database;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::error::{AppointmentsError, Result};
use crate::support::keys::ParticipantKey;
use crate::traits::HasAppointments;

type Boxed<T> = Pin<Box<dyn Future<Output = laravel::Result<T>> + Send>>;

/// Locks the row keyed `id` `FOR UPDATE`: whether it exists.
type LockFn = fn(ParticipantKey) -> Boxed<bool>;

/// Reads the row keyed `id`: whether it is there, and its display name.
type NameFn = fn(ParticipantKey) -> Boxed<Presence>;

/// A participant's row as the ICS export and the reschedule check see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Presence {
    /// The row is gone (PHP's `morphTo` finds nothing).
    Gone,
    /// The row is there (or its model isn't registered), with its display name if it has one.
    Present(Option<String>),
}

#[derive(Clone, Copy)]
struct Entry {
    lock: LockFn,
    name: NameFn,
    connection: Option<&'static str>,
}

/// The registry, one entry per morph name.
#[derive(Default)]
pub struct ParticipantModels {
    entries: RwLock<BTreeMap<&'static str, Entry>>,
}

impl std::fmt::Debug for ParticipantModels {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names: Vec<&str> = self
            .entries
            .read()
            .map_or_else(|_| Vec::new(), |entries| entries.keys().copied().collect());
        formatter
            .debug_struct("ParticipantModels")
            .field("models", &names)
            .finish()
    }
}

impl ParticipantModels {
    /// Registers the participant model `M`.
    pub(crate) fn register<M: HasAppointments>(&self) {
        if let Ok(mut entries) = self.entries.write() {
            entries.insert(
                M::META.morph,
                Entry {
                    lock: lock::<M>,
                    name: name::<M>,
                    connection: M::META.connection,
                },
            );
        }
    }

    fn entry(&self, morph: &str) -> Option<Entry> {
        self.entries.read().ok().and_then(|entries| entries.get(morph).copied())
    }

    /// The connection `morph`'s rows live on (`None`: the default one, or not registered).
    pub(crate) fn connection(&self, morph: &str) -> Option<&'static str> {
        self.entry(morph).and_then(|entry| entry.connection)
    }

    /// Locks `participant`'s row for the rest of the enclosing transaction.
    ///
    /// # Errors
    ///
    /// [`AppointmentsError::UnregisteredParticipant`] when its model isn't registered (the lock
    /// is what keeps two bookings of one person apart), `UnsupportedKey` for a key this build
    /// can't store.
    pub(crate) async fn lock(&self, participant: &ModelRef) -> Result<()> {
        let id = crate::support::keys::key_of(participant)?;
        match self.entry(&participant.kind) {
            // A missing row has nothing to lock: the PHP twin skips an unsaved model too.
            Some(entry) => Ok((entry.lock)(id).await.map(|_| ())?),
            None => Err(AppointmentsError::UnregisteredParticipant {
                morph: participant.kind.clone(),
            }),
        }
    }

    /// Whether `participant`'s row exists, and its display name: `None` when the row is gone;
    /// an unregistered model counts as present, without a name.
    pub(crate) async fn display(&self, participant: &ModelRef) -> Result<Presence> {
        let Ok(id) = crate::support::keys::key_of(participant) else {
            return Ok(Presence::Present(None));
        };
        match self.entry(&participant.kind) {
            Some(entry) => Ok((entry.name)(id).await?),
            None => Ok(Presence::Present(None)),
        }
    }
}

fn lock<M: HasAppointments>(id: ParticipantKey) -> Boxed<bool> {
    Box::pin(async move {
        let query = database::query::<M>()
            .filter(col(format!("{}.{}", M::META.table, M::META.key.name())).eq(id))
            .lock_for_update();
        Ok(query.first().await?.is_some())
    })
}

/// A trashed row is gone, as PHP's `morphTo` applies the model's `SoftDeletes` scope; the lock
/// above stays unscoped (PHP's `newQueryWithoutScopes()`).
fn name<M: HasAppointments>(id: ParticipantKey) -> Boxed<Presence> {
    Box::pin(async move {
        let model = database::query_without_trashed::<M>()
            .filter(col(format!("{}.{}", M::META.table, M::META.key.name())).eq(id))
            .first()
            .await?;
        Ok(model.map_or(Presence::Gone, |model| {
            Presence::Present(model.appointment_display_name().filter(|name| !name.is_empty()))
        }))
    })
}

/// The registry in the container; an empty one before the provider registered it.
pub(crate) async fn registry() -> Arc<ParticipantModels> {
    match package_toolkit_for_rust_laravel::app::resolve::<ParticipantModels>().await {
        Ok(models) => models.into(),
        Err(_) => Arc::new(ParticipantModels::default()),
    }
}
