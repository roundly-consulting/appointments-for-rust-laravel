//! The `appointments:*` console commands, with the PHP twin's names and output.

use laravel::console::{Console, command};

use crate::helper::api;

/// Lapses expired appointment approval decisions and requests, and cancels the affected
/// appointments. The count goes to stdout, as the PHP twin's `info()` line does.
#[command("appointments:expire-approvals")]
pub async fn expire_approvals(console: &mut Console) -> laravel::Result<u8> {
    let lapsed = api().await?.expire_approvals().await?;
    console.line(format!("Lapsed {lapsed} expired approval decision(s)."));
    Ok(0)
}
