//! The host fixtures: `users` (named participants with contacts) and `rooms` (a second
//! participant type).

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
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
        })
        .await
}
