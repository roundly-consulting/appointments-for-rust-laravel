//! A participant row (the PHP twin's `Participant` model): one host model taking part in one
//! appointment.

use laravel::db::{Condition, col};
use laravel::model::{Faker, IntoCreate, create, factory, model, update};
use laravel::time::Timestamp;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::Value;

use crate::enums::ParticipantRole;
use crate::error::Result;
use crate::events::ParticipantDeleted;
use crate::models::Appointment;
use crate::support::time::whole_second;

/// A host model (a user, a room, …) taking part in an appointment, with its role and free-form
/// data.
///
/// As with [`Appointment`], the generated `query()` reads trashed rows too; filter by
/// [`Participant::kept()`].
#[model(table = "appointment_participants", morph = "appointment_participant")]
pub struct Participant {
    /// The key.
    pub id: i64,
    /// The appointment's key.
    pub appointment_id: i64,
    /// The participating model's morph name.
    pub participant_type: String,
    /// The participating model's key: an integer by default, a UUID or ULID with the `uuid-keys` /
    /// `ulid-keys` feature.
    pub participant_id: crate::support::keys::ParticipantKey,
    /// Its role.
    pub role: Option<ParticipantRole>,
    /// Free-form data (a JSON object).
    pub meta: Option<Value>,
    /// When it was created.
    pub created_at: Option<Timestamp>,
    /// When it last changed.
    pub updated_at: Option<Timestamp>,
    /// When it was removed.
    pub deleted_at: Option<Timestamp>,
}

impl Participant {
    /// Live rows (the PHP `SoftDeletes` scope).
    #[must_use]
    pub fn kept() -> Condition {
        col("appointment_participants.deleted_at").is_null()
    }

    /// Removed rows only.
    #[must_use]
    pub fn only_trashed() -> Condition {
        col("appointment_participants.deleted_at").is_not_null()
    }

    /// The rows of `participant`, by morph name and key.
    #[must_use]
    pub fn of(participant: &ModelRef) -> Condition {
        match crate::support::keys::key_of(participant) {
            Ok(id) => Self::participant_type.eq(participant.kind.clone()) & Self::participant_id.eq(id),
            Err(_) => laravel::db::any(Vec::<Condition>::new()),
        }
    }

    /// The participating model.
    #[must_use]
    pub fn participant(&self) -> ModelRef {
        ModelRef::new(self.participant_type.clone(), self.participant_id)
    }

    /// This row as a host-model reference (`{type: "appointment_participant", id}`).
    #[must_use]
    pub fn model_ref(&self) -> ModelRef {
        ModelRef::new(<Self as laravel::model::Model>::META.morph, self.id)
    }

    /// Whether it was removed.
    #[must_use]
    pub fn trashed(&self) -> bool {
        self.deleted_at.is_some()
    }

    /// Its appointment, trashed or not.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn appointment(&self) -> Result<Option<Appointment>> {
        Ok(Appointment::query()
            .filter(Appointment::id.eq(self.appointment_id))
            .first()
            .await?)
    }

    /// Removes it (soft): fires `ParticipantDeleted` only, as PHP's soft delete does.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn trash(&mut self) -> Result<()> {
        // In a transaction, so a listener failing after the commit is reported, not returned.
        let trashed = crate::support::lock::transaction(&[], async || {
            let mut row = self.clone();
            update!(row {
                deleted_at: Some(whole_second(laravel::now().timestamp()))
            })
            .quietly()
            .await?;
            ParticipantDeleted {
                participant: row.clone(),
            }
            .dispatch()
            .await?;
            Ok(row)
        })
        .await?;
        *self = trashed;
        Ok(())
    }
}

/// Builds participant rows: a `user` attending appointment 0 (chain
/// [`for_appointment`](Self::for_appointment) and [`participant`](Self::participant)).
#[factory(Participant)]
pub struct ParticipantFactory;

/// A random participant key of this build's type.
#[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
fn fake_key(fake: &mut Faker) -> crate::support::keys::ParticipantKey {
    fake.number(1..=i64::from(i32::MAX))
}

/// A random participant key of this build's type.
#[cfg(feature = "uuid-keys")]
fn fake_key(fake: &mut Faker) -> crate::support::keys::ParticipantKey {
    fake.uuid()
}

/// A random participant key of this build's type.
#[cfg(feature = "ulid-keys")]
fn fake_key(fake: &mut Faker) -> crate::support::keys::ParticipantKey {
    fake.ulid().into()
}

impl ParticipantFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Participant> {
        create!(Participant {
            appointment_id: 0,
            participant_type: "user",
            participant_id: fake_key(fake),
        })
    }

    /// Of `appointment`.
    #[must_use]
    pub fn for_appointment(self, appointment: &Appointment) -> Self {
        let id = appointment.id;
        self.state(move |row, _| row.appointment_id(id))
    }

    /// For `participant` (an integer key; any other leaves the default).
    #[must_use]
    pub fn participant(self, participant: &ModelRef) -> Self {
        let kind = participant.kind.clone();
        let id = crate::support::keys::key_of(participant).ok();
        self.state(move |row, _| match id {
            Some(id) => row.participant_type(kind.clone()).participant_id(id),
            None => row,
        })
    }

    /// With `role`.
    #[must_use]
    pub fn role(self, role: ParticipantRole) -> Self {
        self.state(move |row, _| row.role(Some(role)))
    }
}
