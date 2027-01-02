//! Time limits for project setup and the dev server, shortened by tests.

#[cfg(feature = "testing")]
use std::cell::Cell;
use std::time::Duration;

/// The millisecond limits of project setup and the dev server.
#[derive(Clone, Copy)]
pub struct ProjectTiming {
    pub command_each_ms: u64,
    pub command_all_ms: u64,
    pub ready_ms: u64,
    pub ready_runner_ms: u64,
    pub no_ready_ms: u64,
    pub watch_ms: u64,
    pub attach_ms: u64,
    pub stop_term_ms: u64,
    pub stop_kill_ms: u64,
    pub stop_poll_ms: u64,
}

impl Default for ProjectTiming {
    fn default() -> Self {
        Self {
            command_each_ms: 600_000,
            command_all_ms: 1_200_000,
            ready_ms: 120_000,
            ready_runner_ms: 130_000,
            no_ready_ms: 3_000,
            watch_ms: 1_000,
            attach_ms: 3_000,
            stop_term_ms: 5_000,
            stop_kill_ms: 2_000,
            stop_poll_ms: 200,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Timing {
    pub(crate) command_each: Duration,
    pub(crate) command_all: Duration,
    pub(crate) ready_seconds_ms: u64,
    pub(crate) ready_runner: Duration,
    pub(crate) no_ready_wait: Duration,
    pub(crate) watch_interval: Duration,
    pub(crate) attach_timeout: Duration,
    pub(crate) stop_term_wait: Duration,
    pub(crate) stop_kill_wait: Duration,
    pub(crate) stop_poll: Duration,
}

impl From<ProjectTiming> for Timing {
    fn from(limits: ProjectTiming) -> Self {
        Self {
            command_each: Duration::from_millis(limits.command_each_ms),
            command_all: Duration::from_millis(limits.command_all_ms),
            ready_seconds_ms: limits.ready_ms,
            ready_runner: Duration::from_millis(limits.ready_runner_ms),
            no_ready_wait: Duration::from_millis(limits.no_ready_ms),
            watch_interval: Duration::from_millis(limits.watch_ms),
            attach_timeout: Duration::from_millis(limits.attach_ms),
            stop_term_wait: Duration::from_millis(limits.stop_term_ms),
            stop_kill_wait: Duration::from_millis(limits.stop_kill_ms),
            stop_poll: Duration::from_millis(limits.stop_poll_ms),
        }
    }
}

#[cfg(feature = "testing")]
static OVERRIDE: std::sync::Mutex<Option<Timing>> = std::sync::Mutex::new(None);

#[cfg(feature = "testing")]
pub(crate) fn set(limits: ProjectTiming) {
    let mut slot = match OVERRIDE.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    *slot = Some(limits.into());
}

pub(crate) fn current() -> Timing {
    #[cfg(feature = "testing")]
    {
        let slot = match OVERRIDE.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        if let Some(timing) = *slot {
            return timing;
        }
    }
    ProjectTiming::default().into()
}

/// How long a person's route waits before answering `{}` while a job is only being admitted.
const ROUTE_WAIT: Duration = Duration::from_secs(4);

#[cfg(feature = "testing")]
std::thread_local! {
    static ROUTE_WAIT_MS: Cell<Option<u64>> = const { Cell::new(None) };
}

pub(crate) fn route_wait() -> Duration {
    #[cfg(feature = "testing")]
    if let Some(ms) = ROUTE_WAIT_MS.with(Cell::get) {
        return Duration::from_millis(ms);
    }
    ROUTE_WAIT
}

#[cfg(feature = "testing")]
pub(crate) fn set_route_wait_ms(ms: u64) {
    ROUTE_WAIT_MS.with(|slot| slot.set(Some(ms)));
}
