//! Creating Spaces.

use std::sync::Arc;

use pasokon_core::{Binding, CoreError, ErrorCode, Guest, Lease, SpaceId, SpaceRecord};
use tokio::sync::oneshot;

use crate::backend::{CreateProgress, CreateRequest, ProgressSink};

use super::state::{Hub, OpState, touch_op_version};
use super::types::{
    Operation, OperationHandle, cancelled_create_error, operation_panicked, save_failed,
};

impl Hub {
    pub async fn create(
        self: &Arc<Self>,
        name: &str,
        guest: Guest,
        workspace: Option<Binding>,
    ) -> Result<(SpaceId, OperationHandle), CoreError> {
        let id = self.generate_id()?;
        let now = self.now();
        let record = SpaceRecord {
            id,
            name: name.to_string(),
            backend: self.backend.kind(),
            guest,
            paused_by_person: false,
            binding: workspace,
            removed_workspace: None,
            lease: Lease::new(now),
            created_at: now,
            last_active_at: now,
        };
        let (handle, sender) = self.op_channel(id);
        let (verdict_sender, verdict_receiver) = oneshot::channel();
        {
            let mut inner = self.lock();
            inner.state.add(record)?;
            inner.ops.insert(
                id,
                OpState {
                    kind: Operation::Create,
                    detail: None,
                    by_person: false,
                },
            );
            inner.cancelled_creates.remove(&id);
            touch_op_version(&mut inner, id);
            drop(inner);
            self.bump();
        }
        let hub = Arc::clone(self);
        let runner = Arc::clone(self);
        let joined = tokio::spawn(async move {
            runner.create_body(id, verdict_sender, sender).await;
        });
        tokio::spawn(async move {
            if joined.await.is_err() {
                hub.abort_create_panicked(id).await;
            }
        });
        match verdict_receiver.await {
            Ok(Ok(())) => Ok((id, handle)),
            Ok(Err(error)) => Err(error),
            Err(_) => Err(operation_panicked()),
        }
    }

    fn generate_id(&self) -> Result<SpaceId, CoreError> {
        for _ in 0..16 {
            let value = match getrandom::u64() {
                Ok(value) => value,
                Err(_) => return Err(id_failed()),
            };
            let id = SpaceId::from_bytes(value.to_be_bytes());
            let exists = {
                let inner = self.lock();
                inner.state.spaces.contains_key(&id)
            };
            if !exists {
                return Ok(id);
            }
        }
        Err(id_failed())
    }

    async fn create_body(
        self: &Arc<Self>,
        id: SpaceId,
        verdict: oneshot::Sender<Result<(), CoreError>>,
        sender: oneshot::Sender<Result<(), CoreError>>,
    ) {
        let limits = match self.reserve_start(id).await {
            Ok(limits) => limits,
            Err(error) => {
                self.remove_provisional(id);
                self.refresh().await;
                let _ = verdict.send(Err(error.clone()));
                let _ = sender.send(Err(error));
                return;
            }
        };
        let cancelled = {
            let inner = self.lock();
            inner.cancelled_creates.contains(&id)
        };
        if cancelled {
            self.release_start(id).await;
            self.remove_provisional(id);
            self.refresh().await;
            let error = cancelled_create_error();
            let _ = verdict.send(Err(error.clone()));
            let _ = sender.send(Err(error));
            return;
        }
        let saved = {
            let mut inner = self.lock();
            if inner.cancelled_creates.contains(&id) {
                false
            } else {
                self.persist(&mut inner)
            }
        };
        if !saved {
            self.release_start(id).await;
            let cancelled_now = {
                let inner = self.lock();
                inner.cancelled_creates.contains(&id)
            };
            self.remove_provisional(id);
            self.refresh().await;
            let error = if cancelled_now {
                cancelled_create_error()
            } else {
                save_failed()
            };
            let _ = verdict.send(Err(error.clone()));
            let _ = sender.send(Err(error));
            return;
        }
        self.bump();
        let _ = verdict.send(Ok(()));
        let weak = Arc::downgrade(self);
        let progress: ProgressSink = Arc::new(move |detail: CreateProgress| {
            if let Some(hub) = weak.upgrade() {
                {
                    let mut inner = hub.lock();
                    if let Some(op) = inner.ops.get_mut(&id)
                        && op.kind == Operation::Create
                    {
                        op.detail = Some(detail);
                    }
                }
                hub.bump();
            }
        });
        let request = CreateRequest {
            id,
            memory_mb: limits.memory_mb,
        };
        let outcome = self.backend.create(request, progress).await;
        self.release_start(id).await;
        let normal_result = {
            let mut inner = self.lock();
            if inner.cancelled_creates.contains(&id) {
                None
            } else {
                inner.ops.remove(&id);
                touch_op_version(&mut inner, id);
                match &outcome {
                    Ok(created) => {
                        inner.failures.remove(&id);
                        inner.runtime.insert(id, created.clone());
                        Some(Ok(()))
                    }
                    Err(error) => {
                        inner.failures.insert(id, error.message.clone());
                        Some(Err(error.clone()))
                    }
                }
            }
        };
        if let Some(result) = normal_result {
            self.bump();
            self.refresh().await;
            let _ = sender.send(result);
            return;
        }
        self.finish_cancelled_create(id, outcome, sender).await;
    }
}

fn id_failed() -> CoreError {
    CoreError::new(ErrorCode::BackendFailed, "A Space id could not be created.")
}
