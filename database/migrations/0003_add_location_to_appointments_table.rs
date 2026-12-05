//! The venue (the PHP twin's `0003_add_location_to_appointments_table`): a name and its
//! coordinates.

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("appointments", |table| {
            table.string("location").nullable().after("timezone");
            table.decimal("latitude", 10, 7).nullable().after("location");
            table.decimal("longitude", 10, 7).nullable().after("latitude");
            table.index(["latitude", "longitude"]);
        })
        .await
}
