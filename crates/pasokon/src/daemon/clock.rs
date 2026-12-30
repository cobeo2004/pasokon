//! Wall-clock time for the daemon.

use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// A source of milliseconds since 1970.
pub trait Clock: Send + Sync {
    /// Returns the current time in milliseconds since 1970.
    fn now(&self) -> u64;
}

/// The system clock, which never returns a value smaller than one already returned.
pub struct SystemClock {
    last: Mutex<u64>,
}

impl SystemClock {
    /// Creates a system clock with no previous reading.
    pub fn new() -> Self {
        Self {
            last: Mutex::new(0),
        }
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemClock {
    fn now(&self) -> u64 {
        let raw = match SystemTime::now().duration_since(UNIX_EPOCH) {
            Ok(duration) => {
                let millis = duration.as_millis();
                if millis > u128::from(u64::MAX) {
                    u64::MAX
                } else {
                    millis as u64
                }
            }
            Err(_) => 0,
        };
        let mut last = match self.last.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        if raw > *last {
            *last = raw;
        }
        *last
    }
}
