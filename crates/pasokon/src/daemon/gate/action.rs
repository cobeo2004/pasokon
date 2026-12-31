//! The gate loop actions and call outcomes.

use pasokon_core::CoreError;
use tokio_util::sync::CancellationToken;

pub(super) enum Action {
    Proceed {
        epoch: u64,
        call_id: u64,
        cancelled: CancellationToken,
    },
    StartIdle,
    Wait(tokio::time::Instant),
}

pub(super) enum Outcome<T> {
    Done(Result<T, CoreError>),
    Cancelled(CoreError),
}
