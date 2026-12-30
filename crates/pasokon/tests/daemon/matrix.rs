use std::sync::Arc;

use pasokon::backend::fake::{FakeBackend, Op};
use pasokon::daemon::{Hub, Operation, SpaceStatus, SpaceView};
use pasokon_core::{CoreError, ErrorCode, SpaceId};

use crate::support::{ManualClock, create_desk, create_stopped, limits, open, status};

#[derive(Clone, Copy)]
enum OpKind {
    Start,
    Pause,
    Stop,
    Restart,
    Reset,
    Delete,
}

async fn perform(hub: &Arc<Hub>, id: SpaceId, op: OpKind) -> Result<(), CoreError> {
    match op {
        OpKind::Start => hub.start(id).await?.wait().await,
        OpKind::Pause => hub.pause(id, true).await?.wait().await,
        OpKind::Stop => hub.stop(id).await?.wait().await,
        OpKind::Restart => hub.restart(id).await?.wait().await,
        OpKind::Reset => hub.reset(id).await?.wait().await,
        OpKind::Delete => hub.delete(id).await?.wait().await,
    }
}

async fn status_setup(
    name: &str,
    dir: &tempfile::TempDir,
    clock: Arc<ManualClock>,
) -> (Arc<Hub>, SpaceId) {
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake.clone(), dir, limits(3), clock).await;
    let id = match name {
        "running" => create_desk(&hub, "Desk").await,
        "paused" => {
            let id = create_desk(&hub, "Desk").await;
            hub.pause(id, true).await.unwrap().wait().await.unwrap();
            id
        }
        "stopped" => create_stopped(&hub, "Desk").await,
        "failed_running" => {
            let id = create_desk(&hub, "Desk").await;
            fake.fail_next(
                Op::Pause,
                CoreError::new(ErrorCode::BackendFailed, "pause failed"),
            );
            let _ = hub.pause(id, true).await.unwrap().wait().await;
            id
        }
        _ => {
            let id = create_stopped(&hub, "Desk").await;
            fake.fail_next(
                Op::Pause,
                CoreError::new(ErrorCode::BackendFailed, "pause failed"),
            );
            let _ = hub.pause(id, true).await.unwrap().wait().await;
            id
        }
    };
    (hub, id)
}

#[tokio::test]
async fn every_status_against_every_operation() {
    let ops = [
        OpKind::Start,
        OpKind::Pause,
        OpKind::Stop,
        OpKind::Restart,
        OpKind::Reset,
        OpKind::Delete,
    ];
    for state in [
        "running",
        "paused",
        "stopped",
        "failed_running",
        "failed_stopped",
    ] {
        for op in ops {
            let dir = tempfile::tempdir().unwrap();
            let clock = Arc::new(ManualClock::new(1_000));
            let (hub, id) = status_setup(state, &dir, clock).await;
            let result = perform(&hub, id, op).await;
            match (state, op) {
                ("stopped" | "failed_stopped", OpKind::Pause) => {
                    assert_eq!(result.unwrap_err().code, ErrorCode::SpaceNotRunning);
                    assert!(matches!(status(&hub, id), SpaceStatus::Failed { .. }));
                }
                ("failed_running", OpKind::Start) => {
                    result.unwrap();
                    assert!(matches!(status(&hub, id), SpaceStatus::Failed { .. }));
                }
                (_, OpKind::Delete) => {
                    result.unwrap();
                    assert!(view_or_missing(&hub, id).is_none());
                }
                (_, OpKind::Pause) => {
                    result.unwrap();
                    assert_eq!(status(&hub, id), SpaceStatus::Paused { by_person: true });
                }
                (_, OpKind::Stop) => {
                    result.unwrap();
                    assert_eq!(status(&hub, id), SpaceStatus::Stopped);
                }
                (_, OpKind::Start | OpKind::Restart | OpKind::Reset) => {
                    result.unwrap();
                    assert_eq!(status(&hub, id), SpaceStatus::Running);
                }
            }
        }
    }
}

fn view_or_missing(hub: &Arc<Hub>, id: SpaceId) -> Option<SpaceView> {
    hub.snapshot().spaces.into_iter().find(|view| view.id == id)
}

#[tokio::test]
async fn busy_status_returns_space_busy_for_every_operation() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(ManualClock::new(1_000));
    let fake = FakeBackend::new(8_192, 0);
    let hub = open(fake, &dir, limits(3), clock).await;
    let id = create_desk(&hub, "Desk").await;
    let holder = hub.pause(id, false).await.unwrap();
    assert_eq!(
        status(&hub, id),
        SpaceStatus::Busy {
            op: Operation::Pause,
            detail: None,
        }
    );
    for op in [
        OpKind::Start,
        OpKind::Pause,
        OpKind::Stop,
        OpKind::Restart,
        OpKind::Reset,
        OpKind::Delete,
    ] {
        let Err(error) = perform(&hub, id, op).await else {
            panic!("operation on busy space must fail");
        };
        assert_eq!(error.code, ErrorCode::SpaceBusy);
    }
    assert_eq!(
        status(&hub, id),
        SpaceStatus::Busy {
            op: Operation::Pause,
            detail: None,
        }
    );
    holder.wait().await.unwrap();
}
