//! Checks that the in-process script engine builds and evaluates.

use super::checks::Check;

pub(super) async fn check() -> Check {
    if crate::codemode::self_check().await {
        Check::ok("scripts", "Script engine")
    } else {
        Check::failed(
            "scripts",
            "Script engine",
            "The script engine does not work.",
        )
    }
}
