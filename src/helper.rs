//! The facade stand-in: the API registered in the container.

use std::sync::Arc;

use crate::contract::AppointmentsApi;
use crate::error::Result;
use crate::manager::AppointmentsManager;

/// The package's API, as registered in the container: the manager, or a fake in tests. Outside a
/// running application (a unit test, a raw Tokio task) it is the manager.
///
/// # Errors
///
/// None today; the `Result` leaves room for a container failure.
pub async fn appointments() -> Result<Arc<dyn AppointmentsApi>> {
    api().await
}

pub(crate) async fn api() -> Result<Arc<dyn AppointmentsApi>> {
    if laravel::context::Context::current().is_none() {
        return Ok(Arc::new(AppointmentsManager));
    }
    Ok(match laravel::resolve::<dyn AppointmentsApi>().await {
        Ok(api) => api.into(),
        Err(_) => Arc::new(AppointmentsManager),
    })
}
