//! The caller's own look at a script that should have ended.

use std::time::Duration;

use tokio_util::sync::CancellationToken;

use super::limits::{GRACE_MS, WATCH_MS};
use super::session::Session;
use super::stop::PollStart;

/// Returns once the script was stopped and its thread still has not ended.
///
/// Built-ins such as `Array.prototype.reverse` or a search in a long string never ask
/// the interrupt handler, so the thread can stay in one of them for hours. The stop is
/// set, so such a thread sends nothing more, but only the end of the process ends it.
pub async fn overdue(
    session: &Session,
    poll: &PollStart,
    timeout: Duration,
    cancel: &CancellationToken,
) {
    let stop = session.stop();
    let clock = session.clock();
    while !stop.is_set() {
        tokio::time::sleep(Duration::from_millis(WATCH_MS)).await;
        if cancel.is_cancelled() {
            stop.cancel();
        } else if clock.over() || poll.too_long(timeout) {
            stop.timeout();
        }
    }
    tokio::time::sleep(Duration::from_millis(GRACE_MS)).await;
}
