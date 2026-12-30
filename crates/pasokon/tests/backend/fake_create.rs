use std::sync::Arc;

use cua_spacesd_client::SpacesdClient;
use pasokon::backend::fake::FakeBackend;
use pasokon::backend::{CreatePhase, CreateProgress, CreateRequest, ProgressSink, SpaceBackend};
use pasokon_core::{Power, SpaceId};

fn id(n: u64) -> SpaceId {
    SpaceId::from_bytes(n.to_be_bytes())
}

fn sink() -> (
    ProgressSink,
    tokio::sync::mpsc::UnboundedReceiver<CreatePhase>,
) {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let sink: ProgressSink = Arc::new(move |progress: CreateProgress| {
        let _ = tx.send(progress.phase);
    });
    (sink, rx)
}

async fn dummy_client() -> SpacesdClient {
    let options = cua_spacesd_client::ConnectOptions::parse("http://127.0.0.1:3211")
        .unwrap()
        .probe(false)
        .transport(cua_spacesd_client::TransportPreference::Native);
    SpacesdClient::connect(options).await.unwrap()
}

#[tokio::test]
async fn list_shows_a_creating_space_as_stopped_then_running_from_waiting_for_services() {
    let fake = FakeBackend::new(16_384, 0);
    let hold = fake.hold_create();
    let space = id(70);
    let (sink, mut rx) = sink();
    let task_fake = fake.clone();
    let task = tokio::spawn(async move {
        task_fake
            .create(
                CreateRequest {
                    id: space,
                    memory_mb: 2048,
                },
                sink,
            )
            .await
    });
    loop {
        if rx.recv().await == Some(CreatePhase::Creating) {
            break;
        }
    }
    let listed = fake.list().await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].runtime.name, space.container_name());
    assert_eq!(listed[0].runtime.power, Power::Stopped);
    assert_eq!(listed[0].memory_mb, 2048);

    hold.release();
    loop {
        if rx.recv().await == Some(CreatePhase::WaitingForServices) {
            break;
        }
    }
    let listed = fake.list().await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].runtime.power, Power::Running);
    assert_eq!(listed[0].memory_mb, 2048);

    let created = task.await.unwrap().unwrap();
    assert_eq!(created.runtime.power, Power::Running);
    assert_eq!(fake.list().await.unwrap().len(), 1);
}

#[tokio::test]
async fn set_client_before_create_is_kept_and_a_dropped_create_frees_the_id_and_entry() {
    let fake = FakeBackend::new(16_384, 0);
    let space = id(71);
    let mine = dummy_client().await;
    fake.set_client(space, mine.clone());
    fake.create(
        CreateRequest {
            id: space,
            memory_mb: 1024,
        },
        Arc::new(|_| {}),
    )
    .await
    .unwrap();
    let got = fake.connect(space).await.unwrap();
    assert_eq!(format!("{got:?}"), format!("{mine:?}"));

    let dropped = id(72);
    let hold = fake.hold_create();
    let (sink, mut rx) = sink();
    let task_fake = fake.clone();
    let task = tokio::spawn(async move {
        task_fake
            .create(
                CreateRequest {
                    id: dropped,
                    memory_mb: 1024,
                },
                sink,
            )
            .await
    });
    loop {
        if rx.recv().await == Some(CreatePhase::Creating) {
            break;
        }
    }
    task.abort();
    let _ = task.await;
    let listed = fake.list().await.unwrap();
    assert!(
        !listed
            .iter()
            .any(|item| item.runtime.name == dropped.container_name())
    );
    hold.release();
    fake.create(
        CreateRequest {
            id: dropped,
            memory_mb: 1024,
        },
        Arc::new(|_| {}),
    )
    .await
    .unwrap();
    assert_eq!(fake.list().await.unwrap().len(), 2);
}
