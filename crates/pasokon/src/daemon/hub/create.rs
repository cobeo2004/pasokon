//! Creating Spaces and cancelling creates.

use std::sync::Arc;

use pasokon_core::{Binding, CoreError, ErrorCode, Guest, Lease, SpaceId, SpaceRecord};

use crate::backend::{CreateProgress, CreateRequest, ProgressSink};

use super::state::{Hub, OpState};
use super::types::{Operation, OperationHandle, save_failed, space_not_found_error};

impl Hub {
    /// Generates a new id, reserves a start place, saves the record and starts the container.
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
        {
            let inner = self.lock();
            let mut probe = inner.state.clone();
            probe.add(record.clone())?;
        }
        self.reserve_start(id).await?;
        let added = {
            let mut inner = self.lock();
            let previous = inner.state.clone();
            match inner.state.add(record) {
                Ok(()) => {
                    if self.persist(&mut inner) {
                        inner.ops.insert(
                            id,
                            OpState {
                                kind: Operation::Create,
                                detail: None,
                            },
                        );
                        self.bump();
                        Ok(())
                    } else {
                        inner.state = previous;
                        Err(save_failed())
                    }
                }
                Err(error) => Err(error),
            }
        };
        if let Err(error) = added {
            self.release_start(id).await;
            return Err(error);
        }
        let (handle, sender) = self.op_channel(id);
        let hub = Arc::clone(self);
        tokio::spawn(async move {
            let result = hub.run_create(id).await;
            hub.release_start(id).await;
            hub.finish_operation(id, result, sender).await;
        });
        Ok((id, handle))
    }

    /// Cancels a running create and removes its record once the create has ended.
    pub async fn cancel_create(&self, id: SpaceId) -> Result<(), CoreError> {
        {
            let mut inner = self.lock();
            if !inner.state.spaces.contains_key(&id) {
                return Err(space_not_found_error());
            }
            let creating = inner
                .ops
                .get(&id)
                .is_some_and(|op| op.kind == Operation::Create);
            if !creating {
                return Err(CoreError::new(
                    ErrorCode::InvalidInput,
                    "No create is running for this space.",
                ));
            }
            inner.cancelled_creates.insert(id);
        }
        self.backend.cancel_create(id).await?;
        let mut receiver = self.changes.subscribe();
        loop {
            let _ = *receiver.borrow_and_update();
            let creating = {
                let inner = self.lock();
                inner
                    .ops
                    .get(&id)
                    .is_some_and(|op| op.kind == Operation::Create)
            };
            if !creating {
                break;
            }
            if receiver.changed().await.is_err() {
                break;
            }
        }
        let mut inner = self.lock();
        let previous = inner.state.clone();
        if inner.state.remove(id).is_err() {
            return Ok(());
        }
        self.commit(&mut inner, previous)?;
        inner.runtime.remove(&id);
        inner.failures.remove(&id);
        inner
            .orphans
            .retain(|orphan| SpaceId::from_container_name(&orphan.runtime.name) != Some(id));
        drop(inner);
        self.bump();
        Ok(())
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

    async fn run_create(self: &Arc<Self>, id: SpaceId) -> Result<(), CoreError> {
        {
            let inner = self.lock();
            if inner.cancelled_creates.contains(&id) {
                return Err(cancelled_create());
            }
        }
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
            memory_mb: self.limits.memory_mb,
        };
        let created = self.backend.create(request, progress).await?;
        {
            let mut inner = self.lock();
            inner.runtime.insert(id, created);
        }
        Ok(())
    }
}

fn id_failed() -> CoreError {
    CoreError::new(ErrorCode::BackendFailed, "A Space id could not be created.")
}

fn cancelled_create() -> CoreError {
    CoreError::new(ErrorCode::BackendFailed, "The create was cancelled.")
}
