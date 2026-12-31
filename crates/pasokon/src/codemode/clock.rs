//! The script wall clock, which can pause while waiting for a person.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rquickjs::{Ctx, Function, Value};

use tokio::sync::Notify;

use super::limits::MAX_SLEEP_MS;
use super::session::Session;

struct State {
    used: Duration,
    running_since: Option<Instant>,
}

/// Wall time used so far plus the present running stretch.
pub struct Clock {
    timeout: Duration,
    state: Mutex<State>,
    resumed: Notify,
}

impl Clock {
    /// Starts a running clock with a fixed timeout.
    pub fn new(timeout: Duration) -> Self {
        Self {
            timeout,
            state: Mutex::new(State {
                used: Duration::ZERO,
                running_since: Some(Instant::now()),
            }),
            resumed: Notify::new(),
        }
    }

    /// Time used by the script so far.
    pub fn elapsed(&self) -> Duration {
        let state = self.lock();
        let running = match state.running_since {
            Some(since) => since.elapsed(),
            None => Duration::ZERO,
        };
        state.used.saturating_add(running)
    }

    /// True when the clock has reached its timeout.
    pub fn over(&self) -> bool {
        self.elapsed() >= self.timeout
    }

    /// Stops counting until [`Clock::resume`].
    pub fn pause(&self) {
        let mut state = self.lock();
        if let Some(since) = state.running_since.take() {
            state.used = state.used.saturating_add(since.elapsed());
        }
    }

    /// Starts counting again.
    pub fn resume(&self) {
        let mut state = self.lock();
        if state.running_since.is_none() {
            state.running_since = Some(Instant::now());
        }
        drop(state);
        self.resumed.notify_one();
    }

    /// Waits until the clock reaches its timeout, ignoring paused time.
    pub async fn wait_until_over(&self) {
        loop {
            let (remaining, running) = {
                let state = self.lock();
                let running = match state.running_since {
                    Some(since) => since.elapsed(),
                    None => Duration::ZERO,
                };
                (
                    self.timeout
                        .saturating_sub(state.used.saturating_add(running)),
                    state.running_since.is_some(),
                )
            };
            if remaining.is_zero() {
                return;
            }
            if !running {
                self.resumed.notified().await;
                continue;
            }
            tokio::select! {
                _ = tokio::time::sleep(remaining) => {}
                _ = self.resumed.notified() => {}
            }
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        match self.state.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}

/// Builds the native `sleepNative` promise.
pub fn sleep_function<'js>(
    ctx: Ctx<'js>,
    session: Arc<Session>,
) -> rquickjs::Result<Function<'js>> {
    Function::new(
        ctx,
        move |ctx: Ctx<'js>, ms: f64| -> rquickjs::Result<Value<'js>> {
            let (promise, resolve, reject) = ctx.promise()?;
            if !ms.is_finite() || !(0.0..=MAX_SLEEP_MS).contains(&ms) {
                let issued = session.issue(
                    "invalid_input",
                    "sleep takes a number from 0 to 300000.",
                    Some("sleep"),
                );
                if let Ok(text) = rquickjs::String::from_str(ctx.clone(), &issued.marker()) {
                    let _ = reject.call::<_, ()>((text.into_value(),));
                }
                return Ok(promise.into_value());
            }
            let millis = ms as u64;
            ctx.spawn(async move {
                tokio::time::sleep(Duration::from_millis(millis)).await;
                let _ = resolve.call::<_, ()>(());
            });
            Ok(promise.into_value())
        },
    )
}
