//! The one stop: first reason, flag and wake-up.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use tokio_util::sync::CancellationToken;

/// Why a hard stop happened.
#[derive(Clone)]
pub struct Reason {
    /// The report code.
    pub code: &'static str,
    /// The report message.
    pub message: String,
}

impl Reason {
    /// A fixed timeout stop.
    pub fn script_timeout() -> Self {
        Self::new("script_timeout", "The script ran out of time.")
    }

    /// A fixed cancellation stop.
    pub fn cancelled() -> Self {
        Self::new("cancelled", "The script was cancelled.")
    }

    /// A fixed call-limit stop.
    pub fn tool_call_limit_exceeded() -> Self {
        Self::new(
            "tool_call_limit_exceeded",
            "A script can make at most 50 calls.",
        )
    }

    /// A stop because an answer did not fit in the script's heap.
    pub fn out_of_memory() -> Self {
        Self::new("script_oom", "The script ran out of memory.")
    }

    /// A stop from a daemon error code and message.
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

/// The first hard stop of one run.
pub struct Stop {
    reason: Mutex<Option<Reason>>,
    flag: AtomicBool,
    token: CancellationToken,
}

impl Stop {
    /// A run with no stop yet.
    pub fn new() -> Self {
        Self {
            reason: Mutex::new(None),
            flag: AtomicBool::new(false),
            token: CancellationToken::new(),
        }
    }

    /// Sets the stop only if no earlier reason was set.
    pub fn set(&self, reason: Reason) {
        let mut guard = match self.reason.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        if guard.is_none() {
            *guard = Some(reason);
            self.flag.store(true, Ordering::Release);
            self.token.cancel();
        }
    }

    /// True once any stop reason is set.
    pub fn is_set(&self) -> bool {
        self.flag.load(Ordering::Acquire)
    }

    /// The first stop reason, if any.
    pub fn reason(&self) -> Option<Reason> {
        let guard = match self.reason.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.clone()
    }

    /// Waits for the stop flag or token.
    pub fn wait(&self) -> impl Future<Output = ()> + '_ {
        self.token.cancelled()
    }

    /// Stops for the script timeout.
    pub fn timeout(&self) {
        self.set(Reason::script_timeout());
    }

    /// Stops because the caller cancelled or dropped the run.
    pub fn cancel(&self) {
        self.set(Reason::cancelled());
    }
}

/// The start of the present poll of the script future.
pub struct PollStart {
    start: Mutex<Option<Instant>>,
}

impl PollStart {
    /// A tracker with no poll yet.
    pub fn new() -> Self {
        Self {
            start: Mutex::new(None),
        }
    }

    /// Records the start of a poll.
    pub fn mark(&self) {
        let mut guard = match self.start.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        *guard = Some(Instant::now());
    }

    /// Records that the poll is over.
    pub fn clear(&self) {
        let mut guard = match self.start.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        *guard = None;
    }

    /// True when the present poll lasted longer than `timeout`.
    pub fn too_long(&self, timeout: Duration) -> bool {
        let guard = match self.start.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        match *guard {
            Some(start) => start.elapsed() > timeout,
            None => false,
        }
    }
}

/// Wraps the script future and records the start of every poll.
pub struct Tracked<F> {
    inner: Pin<Box<F>>,
    poll: Arc<PollStart>,
}

impl<F> Tracked<F> {
    /// Wraps one future with the poll tracker.
    pub fn new(inner: F, poll: Arc<PollStart>) -> Self {
        Self {
            inner: Box::pin(inner),
            poll,
        }
    }
}

impl<F: Future> Future for Tracked<F> {
    type Output = F::Output;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        this.poll.mark();
        let result = this.inner.as_mut().poll(cx);
        this.poll.clear();
        result
    }
}

/// Cancels the run when dropped unless disarmed.
pub struct CancelGuard {
    stop: Arc<Stop>,
    pub armed: bool,
}

impl CancelGuard {
    pub fn new(stop: Arc<Stop>) -> Self {
        Self { stop, armed: true }
    }
}

impl Drop for CancelGuard {
    fn drop(&mut self) {
        if self.armed {
            self.stop.cancel();
        }
    }
}
