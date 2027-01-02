//! Time limits for project setup and the dev server, shortened by tests.

use std::time::Duration;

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

impl Timing {
    fn real() -> Self {
        Self {
            command_each: Duration::from_secs(600),
            command_all: Duration::from_secs(1_200),
            ready_seconds_ms: 120_000,
            ready_runner: Duration::from_secs(130),
            no_ready_wait: Duration::from_secs(3),
            watch_interval: Duration::from_secs(1),
            attach_timeout: Duration::from_secs(3),
            stop_term_wait: Duration::from_secs(5),
            stop_kill_wait: Duration::from_secs(2),
            stop_poll: Duration::from_millis(200),
        }
    }
}

#[cfg(feature = "testing")]
static OVERRIDE: std::sync::Mutex<Option<Timing>> = std::sync::Mutex::new(None);

#[cfg(feature = "testing")]
pub(crate) fn set(
    command_each_ms: u64,
    command_all_ms: u64,
    ready_ms: u64,
    ready_runner_ms: u64,
    no_ready_ms: u64,
    watch_ms: u64,
    attach_ms: u64,
    stop_term_ms: u64,
    stop_kill_ms: u64,
    stop_poll_ms: u64,
) {
    let timing = Timing {
        command_each: Duration::from_millis(command_each_ms),
        command_all: Duration::from_millis(command_all_ms),
        ready_seconds_ms: ready_ms,
        ready_runner: Duration::from_millis(ready_runner_ms),
        no_ready_wait: Duration::from_millis(no_ready_ms),
        watch_interval: Duration::from_millis(watch_ms),
        attach_timeout: Duration::from_millis(attach_ms),
        stop_term_wait: Duration::from_millis(stop_term_ms),
        stop_kill_wait: Duration::from_millis(stop_kill_ms),
        stop_poll: Duration::from_millis(stop_poll_ms),
    };
    let mut slot = match OVERRIDE.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    *slot = Some(timing);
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
    Timing::real()
}
