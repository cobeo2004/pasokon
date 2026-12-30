use std::sync::Arc;

use pasokon::backend::fake::{FakeBackend, Op};
use pasokon::backend::{
    CreatePhase, CreateProgress, CreateRequest, ProgressSink, SpaceBackend, SpaceRuntime,
    live_spaces,
};
use pasokon_core::{
    Backend, CoreError, DockerMemory, ErrorCode, Guest, Lease, Limits, Power, Runtime, SpaceId,
    SpaceRecord, StartGate, State, reconcile,
};

use crate::contract;

fn id(n: u64) -> SpaceId {
    SpaceId::from_bytes(n.to_be_bytes())
}

fn stopped_runtime(space: SpaceId, memory_mb: u64) -> SpaceRuntime {
    SpaceRuntime {
        runtime: Runtime {
            runtime_id: format!("fake-{space}"),
            name: space.container_name(),
            power: Power::Stopped,
            created_at: Some(0),
        },
        memory_mb,
    }
}

fn record(space: SpaceId, name: &str) -> SpaceRecord {
    SpaceRecord {
        id: space,
        name: name.to_string(),
        backend: Backend::Docker,
        guest: Guest::Linux,
        paused_by_person: false,
        binding: None,
        removed_workspace: None,
        lease: Lease::new(0),
        created_at: 0,
        last_active_at: 0,
    }
}

#[tokio::test]
async fn fake_backend_passes_the_shared_contract() {
    let fake = FakeBackend::new(16_384, 0);
    contract::check_all(&fake).await;
}

#[tokio::test]
async fn cancel_during_a_held_create_returns_the_cancelled_error_and_leaves_nothing() {
    let fake = FakeBackend::new(16_384, 0);
    let guard = fake.hold_create();
    let space = id(1);
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let sink: ProgressSink = Arc::new(move |progress: CreateProgress| {
        let _ = tx.send(progress.phase);
    });
    let task_fake = fake.clone();
    let create = tokio::spawn(async move {
        task_fake
            .create(
                CreateRequest {
                    id: space,
                    memory_mb: 1024,
                },
                sink,
            )
            .await
    });
    loop {
        let phase = rx.recv().await.expect("progress before cancel");
        if phase == CreatePhase::Creating {
            break;
        }
    }
    fake.cancel_create(space).await.unwrap();
    let error = create.await.unwrap().expect_err("create must fail");
    assert_eq!(error.code, ErrorCode::BackendFailed);
    assert_eq!(error.message, "The create was cancelled.");
    guard.release();
    assert!(fake.list().await.unwrap().is_empty());
    assert!(
        fake.calls()
            .contains(&pasokon::backend::fake::Call::CancelCreate(space))
    );
}

#[tokio::test]
async fn releasing_a_held_create_lets_it_finish_running() {
    let fake = FakeBackend::new(16_384, 0);
    let guard = fake.hold_create();
    let space = id(2);
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let sink: ProgressSink = Arc::new(move |progress: CreateProgress| {
        let _ = tx.send(progress.phase);
    });
    let task_fake = fake.clone();
    let create = tokio::spawn(async move {
        task_fake
            .create(
                CreateRequest {
                    id: space,
                    memory_mb: 1024,
                },
                sink,
            )
            .await
    });
    loop {
        let phase = rx.recv().await.expect("progress");
        if phase == CreatePhase::Creating {
            break;
        }
    }
    guard.release();
    let created = create.await.unwrap().unwrap();
    assert_eq!(created.runtime.power, Power::Running);
    assert_eq!(fake.list().await.unwrap().len(), 1);
}

#[tokio::test]
async fn cancel_create_is_ok_when_idle_and_never_deletes_a_finished_space() {
    let fake = FakeBackend::new(16_384, 0);
    let space = id(3);
    fake.cancel_create(space).await.unwrap();
    fake.create(
        CreateRequest {
            id: space,
            memory_mb: 1024,
        },
        Arc::new(|_| {}),
    )
    .await
    .unwrap();
    fake.cancel_create(space).await.unwrap();
    let list = fake.list().await.unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].runtime.name, space.container_name());
}

#[tokio::test]
async fn fail_next_fails_one_call_without_side_effects_and_records_calls() {
    let fake = FakeBackend::new(16_384, 512);
    fake.fail_next(
        Op::List,
        CoreError::new(ErrorCode::BackendFailed, "injected list failure"),
    );
    let error = fake.list().await.unwrap_err();
    assert_eq!(error.message, "injected list failure");
    assert!(fake.list().await.unwrap().is_empty());

    let space = id(4);
    fake.fail_next(
        Op::Create,
        CoreError::new(ErrorCode::BackendFailed, "injected create failure"),
    );
    let error = fake
        .create(
            CreateRequest {
                id: space,
                memory_mb: 1024,
            },
            Arc::new(|_| {}),
        )
        .await
        .unwrap_err();
    assert_eq!(error.message, "injected create failure");
    assert!(fake.list().await.unwrap().is_empty());

    fake.create(
        CreateRequest {
            id: space,
            memory_mb: 1024,
        },
        Arc::new(|_| {}),
    )
    .await
    .unwrap();
    fake.fail_next(
        Op::Stop,
        CoreError::new(ErrorCode::BackendFailed, "injected stop failure"),
    );
    let error = fake.stop(space).await.unwrap_err();
    assert_eq!(error.message, "injected stop failure");
    let list = fake.list().await.unwrap();
    assert_eq!(list[0].runtime.power, Power::Running);
    fake.stop(space).await.unwrap();
    let calls = fake.calls();
    assert!(calls.contains(&pasokon::backend::fake::Call::List));
    assert!(!calls.contains(&pasokon::backend::fake::Call::Memory));
    assert!(calls.iter().any(|call| matches!(
        call,
        pasokon::backend::fake::Call::Create(other) if *other == space
    )));
}

#[tokio::test]
async fn memory_reports_configured_totals() {
    let fake = FakeBackend::new(7000, 1234);
    assert_eq!(
        fake.memory().await.unwrap(),
        Some(DockerMemory {
            total_mb: 7000,
            used_by_others_mb: 1234,
        })
    );
}

#[tokio::test]
async fn a_running_space_without_a_client_fails_to_connect() {
    let fake = FakeBackend::new(16_384, 0);
    let space = id(5);
    fake.add(SpaceRuntime {
        runtime: Runtime {
            runtime_id: "fake-5".into(),
            name: space.container_name(),
            power: Power::Running,
            created_at: Some(0),
        },
        memory_mb: 1024,
    });
    let error = fake.connect(space).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::BackendFailed);
}

#[tokio::test]
async fn saved_state_without_a_container_is_missing_and_a_container_without_a_record_is_an_orphan()
{
    let saved = id(10);
    let orphan = id(11);
    let mut state = State::new();
    state.add(record(saved, "Saved")).unwrap();

    let fake = FakeBackend::new(16_384, 0);
    fake.add(SpaceRuntime {
        runtime: Runtime {
            runtime_id: "cid-orphan".into(),
            name: orphan.container_name(),
            power: Power::Running,
            created_at: Some(0),
        },
        memory_mb: 1024,
    });
    let found = fake.list().await.unwrap();
    let runtimes: Vec<Runtime> = found.iter().map(|space| space.runtime.clone()).collect();

    let result = reconcile(&state, &runtimes);
    assert_eq!(result.missing, vec![saved]);
    assert!(result.attached.is_empty());
    assert_eq!(result.orphans.len(), 1);
    assert_eq!(result.orphans[0].name, orphan.container_name());

    let result = reconcile(&State::new(), &runtimes);
    assert!(result.missing.is_empty());
    assert_eq!(result.orphans.len(), 1);
    assert_eq!(result.orphans[0].name, orphan.container_name());
}

#[tokio::test]
async fn start_gate_with_fake_live_spaces_and_memory_fits_only_one_start() {
    let fake = FakeBackend::new(7000, 3000);
    let one = id(20);
    let two = id(21);
    fake.add(stopped_runtime(one, 2048));
    fake.add(stopped_runtime(two, 2048));
    let found = fake.list().await.unwrap();
    let live = live_spaces(&found);
    assert_eq!(live.len(), 2);
    assert!(live.iter().all(|space| space.power == Power::Stopped));
    let memory = fake.memory().await.unwrap();
    assert_eq!(
        memory,
        Some(DockerMemory {
            total_mb: 7000,
            used_by_others_mb: 3000,
        })
    );
    let limits = Limits::default();
    let mut gate = StartGate::new();
    gate.reserve(one, &live, memory, &limits).unwrap();
    let error = gate.reserve(two, &live, memory, &limits).unwrap_err();
    assert_eq!(error.code, ErrorCode::NotEnoughMemory);
    gate.release(one);
    gate.reserve(two, &live, memory, &limits).unwrap();
}
