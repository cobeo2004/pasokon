//! Waiting for a Space's desktop and deciding whether to repair it.

use std::time::Duration;

use cua_spacesd_client::{Error as SpacesdError, SpacesdClient};
use pasokon_core::{CoreError, ErrorCode};
use tokio::time::Instant;

/// What one wait for a Space's desktop found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WaitResult {
    /// The desktop can take input.
    Ready,
    /// The Space serves without a desktop provider until it starts again.
    NoDesktopProvider,
    /// The wait ended for any other reason.
    NotReady,
}

/// What to do after one wait.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Decision {
    Ready,
    Repair,
    Fail,
}

/// Returns the time left before `deadline`, or zero once it has passed.
pub(crate) fn time_left(deadline: Instant, now: Instant) -> Duration {
    deadline.saturating_duration_since(now)
}

/// Waits up to `left` and keeps the three results apart. Zero time still
/// makes one check of at most a second.
pub(crate) async fn wait_ready(client: &SpacesdClient, left: Duration) -> WaitResult {
    classify(client.wait_desktop_ready(left).await)
}

fn classify<T>(result: Result<T, SpacesdError>) -> WaitResult {
    match result {
        Ok(_) => WaitResult::Ready,
        Err(SpacesdError::FeatureUnsupported { .. }) => WaitResult::NoDesktopProvider,
        Err(_) => WaitResult::NotReady,
    }
}

/// Decides whether to take the result, repair once, or give up.
pub(crate) fn decide(result: WaitResult, already_repaired: bool, left: Duration) -> Decision {
    match result {
        WaitResult::Ready => Decision::Ready,
        WaitResult::NoDesktopProvider if !already_repaired && !left.is_zero() => Decision::Repair,
        _ => Decision::Fail,
    }
}

pub(crate) fn not_ready() -> CoreError {
    CoreError::new(
        ErrorCode::BackendFailed,
        "The desktop did not become ready.",
    )
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use cua_spacesd_client::Error as SpacesdError;
    use tokio::time::Instant;

    use super::{Decision, WaitResult, classify, decide, time_left};

    #[test]
    fn classify_tells_the_three_wait_results_apart() {
        assert_eq!(classify::<()>(Ok(())), WaitResult::Ready);
        assert_eq!(
            classify::<()>(Err(SpacesdError::FeatureUnsupported {
                feature: "background_input".into(),
                details: Default::default(),
            })),
            WaitResult::NoDesktopProvider
        );
        assert_eq!(
            classify::<()>(Err(SpacesdError::DesktopNotReady("no display".into()))),
            WaitResult::NotReady
        );
        assert_eq!(
            classify::<()>(Err(SpacesdError::Timeout(Duration::from_secs(1)))),
            WaitResult::NotReady
        );
    }

    #[test]
    fn decide_covers_every_result_repaired_and_time_case() {
        let after = Duration::from_secs(1);
        let cases = [
            (WaitResult::Ready, false, after, Decision::Ready),
            (WaitResult::Ready, false, Duration::ZERO, Decision::Ready),
            (WaitResult::Ready, true, after, Decision::Ready),
            (WaitResult::Ready, true, Duration::ZERO, Decision::Ready),
            (
                WaitResult::NoDesktopProvider,
                false,
                after,
                Decision::Repair,
            ),
            (
                WaitResult::NoDesktopProvider,
                false,
                Duration::ZERO,
                Decision::Fail,
            ),
            (WaitResult::NoDesktopProvider, true, after, Decision::Fail),
            (
                WaitResult::NoDesktopProvider,
                true,
                Duration::ZERO,
                Decision::Fail,
            ),
            (WaitResult::NotReady, false, after, Decision::Fail),
            (WaitResult::NotReady, false, Duration::ZERO, Decision::Fail),
            (WaitResult::NotReady, true, after, Decision::Fail),
            (WaitResult::NotReady, true, Duration::ZERO, Decision::Fail),
        ];
        for (result, repaired, left, expected) in cases {
            assert_eq!(
                decide(result, repaired, left),
                expected,
                "{result:?}, repaired={repaired}, left={left:?}"
            );
        }
    }

    #[test]
    fn time_left_counts_down_to_zero_and_never_goes_negative() {
        let now = Instant::now();
        let deadline = now + Duration::from_secs(5);
        assert_eq!(time_left(deadline, now), Duration::from_secs(5));
        assert_eq!(
            time_left(deadline, now + Duration::from_secs(2)),
            Duration::from_secs(3)
        );
        assert_eq!(time_left(deadline, deadline), Duration::ZERO);
        assert_eq!(
            time_left(deadline, deadline + Duration::from_secs(1)),
            Duration::ZERO
        );
    }
}
