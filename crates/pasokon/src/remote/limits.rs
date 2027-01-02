//! Time limits for remote computers, shortened by tests.

use std::time::Duration;

#[cfg(feature = "testing")]
mod values {
    use std::sync::atomic::{AtomicU64, Ordering};

    pub(super) static CONNECT_MS: AtomicU64 = AtomicU64::new(5_000);
    pub(super) static PROBE_MS: AtomicU64 = AtomicU64::new(8_000);
    pub(super) static DESKTOP_MS: AtomicU64 = AtomicU64::new(20_000);
    pub(super) static NEW_MS: AtomicU64 = AtomicU64::new(40_000);
    pub(super) static CHECK_MS: AtomicU64 = AtomicU64::new(5_000);

    pub(super) fn get(slot: &AtomicU64) -> u64 {
        slot.load(Ordering::Relaxed)
    }
}

#[cfg(feature = "testing")]
pub(super) fn set(connect_ms: u64, probe_ms: u64, desktop_ms: u64, new_ms: u64, check_ms: u64) {
    use std::sync::atomic::Ordering;
    values::CONNECT_MS.store(connect_ms, Ordering::Relaxed);
    values::PROBE_MS.store(probe_ms, Ordering::Relaxed);
    values::DESKTOP_MS.store(desktop_ms, Ordering::Relaxed);
    values::NEW_MS.store(new_ms, Ordering::Relaxed);
    values::CHECK_MS.store(check_ms, Ordering::Relaxed);
}

pub(crate) fn connect_timeout() -> Duration {
    Duration::from_millis(get_connect())
}

pub(crate) fn probe_timeout() -> Duration {
    Duration::from_millis(get_probe())
}

pub(crate) fn desktop_wait() -> Duration {
    Duration::from_millis(get_desktop())
}

pub(crate) fn new_limit() -> Duration {
    Duration::from_millis(get_new())
}

pub(crate) fn check_limit() -> Duration {
    Duration::from_millis(get_check())
}

/// A check without a kept client may have to wait out native gRPC first.
pub(crate) fn first_check_limit() -> Duration {
    probe_timeout().saturating_add(check_limit())
}

#[cfg(feature = "testing")]
fn get_connect() -> u64 {
    values::get(&values::CONNECT_MS)
}

#[cfg(not(feature = "testing"))]
fn get_connect() -> u64 {
    5_000
}

#[cfg(feature = "testing")]
fn get_probe() -> u64 {
    values::get(&values::PROBE_MS)
}

#[cfg(not(feature = "testing"))]
fn get_probe() -> u64 {
    8_000
}

#[cfg(feature = "testing")]
fn get_desktop() -> u64 {
    values::get(&values::DESKTOP_MS)
}

#[cfg(not(feature = "testing"))]
fn get_desktop() -> u64 {
    20_000
}

#[cfg(feature = "testing")]
fn get_new() -> u64 {
    values::get(&values::NEW_MS)
}

#[cfg(not(feature = "testing"))]
fn get_new() -> u64 {
    40_000
}

#[cfg(feature = "testing")]
fn get_check() -> u64 {
    values::get(&values::CHECK_MS)
}

#[cfg(not(feature = "testing"))]
fn get_check() -> u64 {
    5_000
}
