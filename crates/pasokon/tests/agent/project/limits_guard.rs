//! Shared and alone time limits for the project tests.

use pasokon::daemon::{ProjectTiming, set_project_test_limits};
use tokio::sync::{RwLock, RwLockReadGuard, RwLockWriteGuard, Semaphore, SemaphorePermit};

/// One lock for the single process-wide timing value, and four places at once.
static GATE: RwLock<()> = RwLock::const_new(());
static PERMITS: Semaphore = Semaphore::const_new(4);

/// The limits every test that expects things to work runs with.
fn patient_timing() -> ProjectTiming {
    ProjectTiming {
        command_each_ms: 20_000,
        command_all_ms: 40_000,
        ready_ms: 20_000,
        ready_runner_ms: 25_000,
        no_ready_ms: 300,
        watch_ms: 40,
        attach_ms: 5_000,
        stop_term_ms: 5_000,
        stop_kill_ms: 5_000,
        stop_poll_ms: 20,
    }
}

/// Held by a shared test: a place out of four and a read guard on the limits.
pub struct PatientLimits {
    _guard: RwLockReadGuard<'static, ()>,
    _permit: SemaphorePermit<'static>,
}

/// Holds patient limits with only the limits under test made short.
pub struct ShortLimits {
    _guard: RwLockWriteGuard<'static, ()>,
}

impl Drop for ShortLimits {
    fn drop(&mut self) {
        set_project_test_limits(patient_timing());
    }
}

/// Takes a place and a read guard, puts the patient limits in force, and holds both until dropped.
pub async fn patient_limits() -> PatientLimits {
    // No deadlock: a permit is taken before a read guard and short limits take no permit, so a waiter never holds one while waiting for the other.
    let permit = PERMITS.acquire().await.expect("permits are never closed");
    let guard = GATE.read().await;
    set_project_test_limits(patient_timing());
    PatientLimits {
        _guard: guard,
        _permit: permit,
    }
}

/// Takes the write guard, puts the patient limits in force with `change` applied, and puts the
/// patient limits back when dropped.
pub async fn short_limits(change: impl FnOnce(&mut ProjectTiming)) -> ShortLimits {
    let guard = GATE.write().await;
    let mut limits = patient_timing();
    change(&mut limits);
    set_project_test_limits(limits);
    ShortLimits { _guard: guard }
}
