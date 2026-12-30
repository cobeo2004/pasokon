use std::sync::{Arc, Mutex};

use pasokon::backend::{
    CreatePhase, CreateProgress, CreateRequest, ProgressSink, SpaceBackend, SpaceRuntime,
};
use pasokon_core::{ErrorCode, SpaceId};

use super::helpers::{MEMORY_MB, finish_phases, progress_channel, silent};

pub(super) async fn create(backend: &dyn SpaceBackend, id: SpaceId) -> SpaceRuntime {
    let phases = Arc::new(Mutex::new(Vec::new()));
    let captured = phases.clone();
    let sink: ProgressSink = Arc::new(move |progress: CreateProgress| {
        if let Ok(mut phases) = captured.lock() {
            phases.push(progress.phase);
        }
    });
    let result = backend
        .create(
            CreateRequest {
                id,
                memory_mb: MEMORY_MB,
            },
            sink,
        )
        .await;
    let runtime = result.unwrap_or_else(|e| panic!("create {id}: {} ({:?})", e.message, e.code));
    let recorded = match phases.lock() {
        Ok(phases) => phases.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    };
    finish_phases(&recorded, id);
    runtime
}

pub(super) async fn create_observed(
    backend: &dyn SpaceBackend,
    id: SpaceId,
) -> (SpaceRuntime, Vec<CreatePhase>) {
    let (sink, mut rx) = progress_channel();
    let mut future = Box::pin(backend.create(
        CreateRequest {
            id,
            memory_mb: MEMORY_MB,
        },
        sink,
    ));
    let mut phases = Vec::new();
    let mut rx_open = true;
    let mut checked = false;
    let result = loop {
        tokio::select! {
            biased;
            phase = rx.recv(), if rx_open => match phase {
                Some(phase) => {
                    phases.push(phase);
                    if phase == CreatePhase::Creating && !checked {
                        checked = true;
                        let listed = backend.list().await.unwrap();
                        let matching: Vec<_> = listed
                            .iter()
                            .filter(|space| space.runtime.name == id.container_name())
                            .collect();
                        assert!(matching.len() <= 1, "create {id}: more than one list entry");
                        for space in matching {
                            assert_eq!(space.memory_mb, MEMORY_MB, "create {id}: listed memory");
                        }
                        let error = backend
                            .create(CreateRequest { id, memory_mb: MEMORY_MB }, silent())
                            .await
                            .expect_err("second create during create must fail");
                        assert_eq!(error.code, ErrorCode::InvalidInput);
                        assert_eq!(error.message, "This desktop is already being created.");
                    }
                }
                None => rx_open = false,
            },
            result = &mut future => break result,
        }
    };
    while let Ok(phase) = rx.try_recv() {
        phases.push(phase);
    }
    assert!(checked, "create {id}: Creating phase was not reported");
    let runtime = result.unwrap_or_else(|e| panic!("create {id}: {} ({:?})", e.message, e.code));
    finish_phases(&phases, id);
    (runtime, phases)
}
