use std::task::{Context, Waker};
use std::time::Duration;

use pasokon::backend::{CreatePhase, CreateRequest, SpaceBackend, SpaceRuntime};
use pasokon_core::{CoreError, ErrorCode, SpaceId};

use super::helpers::{MEMORY_MB, find_space, progress_channel, silent};

async fn assert_cancelled(
    backend: &dyn SpaceBackend,
    id: SpaceId,
    result: Result<SpaceRuntime, CoreError>,
) {
    let error = result.expect_err("cancelled create must fail");
    assert_eq!(error.code, ErrorCode::BackendFailed);
    assert_eq!(error.message, "The create was cancelled.");
    assert!(
        find_space(backend, id).await.is_none(),
        "cancelled create must leave no list entry"
    );
}

pub(super) async fn cancel_at_start(backend: &dyn SpaceBackend, id: SpaceId) {
    let mut future = Box::pin(backend.create(
        CreateRequest {
            id,
            memory_mb: MEMORY_MB,
        },
        silent(),
    ));
    let first = {
        let mut context = Context::from_waker(Waker::noop());
        future.as_mut().poll(&mut context)
    };
    assert!(
        first.is_pending(),
        "create {id} finished before it could be cancelled"
    );
    let result = tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            backend.cancel_create(id).await.unwrap();
            tokio::select! {
                biased;
                result = &mut future => break result,
                _ = tokio::time::sleep(Duration::from_millis(50)) => {}
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("create {id} did not end within 60 s of cancel_create"));
    assert_cancelled(backend, id, result).await;
}

pub(super) async fn cancel_at_connecting(backend: &dyn SpaceBackend, id: SpaceId) {
    let (sink, mut rx) = progress_channel();
    let mut future = Box::pin(backend.create(
        CreateRequest {
            id,
            memory_mb: MEMORY_MB,
        },
        sink,
    ));
    let mut rx_open = true;
    let mut saw_connecting = false;
    let mut done = None;
    while done.is_none() {
        tokio::select! {
            biased;
            phase = rx.recv(), if rx_open => match phase {
                Some(CreatePhase::Connecting) => {
                    saw_connecting = true;
                    backend.cancel_create(id).await.unwrap();
                }
                Some(_) => {}
                None => rx_open = false,
            },
            result = &mut future => done = Some(result),
        }
    }
    assert!(
        saw_connecting,
        "create {id}: Connecting phase was not reported"
    );
    let result = done.unwrap_or_else(|| panic!("create {id}: no result"));
    assert_cancelled(backend, id, result).await;
}
