//! Who takes part in an appointment (the PHP twin's `0002_create_appointment_participants_table`):
//! any host model, by morph name and key: an integer (`APPOINTMENTS_KEY_TYPE=bigint`), or a UUID
//! / ULID with the `uuid-keys` / `ulid-keys` feature. The unique
//! index keeps one row per model per appointment; a removed participant is restored, not
//! inserted twice.

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("appointment_participants", |table| {
            table.id();
            table.foreign_id("appointment_id");
            #[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
            table.morphs("participant");
            #[cfg(feature = "uuid-keys")]
            table.uuid_morphs("participant");
            #[cfg(feature = "ulid-keys")]
            table.ulid_morphs("participant");
            table.string("role").nullable();
            table.jsonb("meta").nullable();
            table.timestamps();
            table.soft_deletes();
            // Named as in PHP: the derived name (78 characters) is over MySQL's 64-character limit.
            table
                .unique(["appointment_id", "participant_type", "participant_id"])
                .name("appointment_participants_participant_unique");
        })
        .await
}
