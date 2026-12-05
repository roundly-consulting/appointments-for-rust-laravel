//! The appointments (the PHP twin's `0001_create_appointments_table`): `starts_at` / `ends_at`
//! hold UTC, `timezone` the zone the booking was made in.

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("appointments", |table| {
            table.id();
            table.uuid("uuid").unique();
            table.string("name");
            table.text("description").nullable();
            table.string("status").default("pending");
            table.jsonb("meta").nullable();
            table.string("timezone").nullable();
            table.timestamp("starts_at");
            table.timestamp("ends_at").nullable();
            table.integer("duration_minutes").unsigned().nullable();
            table.uuid("recurrence_group").nullable();
            table.timestamps();
            table.soft_deletes();
            table.index("starts_at");
            table.index(["starts_at", "ends_at"]);
            table.index("recurrence_group");
        })
        .await
}
