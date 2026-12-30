//! The idle pause rule.

use crate::lease::Owner;
use crate::limits::{Limits, Power};

/// Returns whether a Space should be paused for inactivity.
pub fn should_pause(
    power: Power,
    owner: Owner,
    running_changes: u32,
    last_active_at: u64,
    now: u64,
    limits: &Limits,
) -> bool {
    if power != Power::Running || owner != Owner::Agent || running_changes != 0 {
        return false;
    }
    if now < last_active_at {
        return false;
    }
    let idle_ms = u64::from(limits.idle_suspend_minutes).saturating_mul(60_000);
    now.saturating_sub(last_active_at) >= idle_ms
}
