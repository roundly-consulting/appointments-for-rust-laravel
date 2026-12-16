//! The host fixtures: `users` (named participants with contacts) and `rooms` (a second
//! participant type, soft-deleted); in the `uuid-keys` / `ulid-keys` builds, `desks` keyed by UUID / ULID.

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("users", |table| {
            table.id();
            table.string("name").default("");
            table.timestamps();
        })
        .await?;
    tx.schema()
        .create("rooms", |table| {
            table.id();
            table.string("name").default("");
            table.timestamp("deleted_at").nullable();
        })
        .await?;
    #[cfg(any(feature = "uuid-keys", feature = "ulid-keys"))]
    tx.schema()
        .create("desks", |table| {
            #[cfg(feature = "uuid-keys")]
            table.uuid("id").primary();
            #[cfg(feature = "ulid-keys")]
            table.ulid("id").primary();
            table.string("name").default("");
        })
        .await?;
    Ok(())
}
