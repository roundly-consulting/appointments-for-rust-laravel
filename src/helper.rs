//! The facade stand-in: the API registered in the container.

use std::sync::Arc;

use crate::contract::AppointmentsApi;
use crate::error::Result;

/// The package's API, as registered in the container: the manager, or a fake in tests.
///
/// # Errors
///
/// [`NoApplication`](package_toolkit_for_rust_laravel::app::NoApplication) (wrapped in
/// [`AppointmentsError::Framework`](crate::AppointmentsError)) outside a running application,
/// never a panic; the container's error when no provider registered the API.
pub async fn appointments() -> Result<Arc<dyn AppointmentsApi>> {
    api().await
}

pub(crate) async fn api() -> Result<Arc<dyn AppointmentsApi>> {
    Ok(package_toolkit_for_rust_laravel::app::resolve::<dyn AppointmentsApi>()
        .await?
        .into())
}
