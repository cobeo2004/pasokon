//! Test hook to shorten the project setup and server time limits.

use super::ProjectTiming;

pub fn set_test_limits(limits: ProjectTiming) {
    super::timing::set(limits);
}

/// Shortens how long a person's project route waits before answering `{}`.
pub fn set_route_wait_ms(ms: u64) {
    super::timing::set_route_wait_ms(ms);
}
