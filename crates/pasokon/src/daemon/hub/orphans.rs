//! Attaching, stopping and deleting orphan container runtimes.

use std::sync::Arc;

use pasokon_core::{CoreError, ErrorCode, Guest, Lease, Power, SpaceId, SpaceRecord};
use tokio::sync::oneshot;

use super::state::{Hub, ensure_open, touch_op_version};
use super::types::{operation_panicked, space_busy_error, space_not_found_error};

impl Hub {
    /// Attaches an orphan runtime to a new saved Space record.
    pub fn attach(&self, runtime_id: &str, name: &str) -> Result<SpaceId, CoreError> {
        let now = self.now();
        let mut inner = self.lock();
        ensure_open(&inner)?;
        let index = match inner
            .orphans
            .iter()
            .position(|orphan| orphan.runtime.runtime_id == runtime_id)
        {
            Some(index) => index,
            None => return Err(space_not_found_error()),
        };
        if inner.orphan_ops.contains(runtime_id) {
            return Err(space_busy_error());
        }
        let orphan = match inner.orphans.get(index) {
            Some(orphan) => orphan.clone(),
            None => return Err(space_not_found_error()),
        };
        let id = match SpaceId::from_container_name(&orphan.runtime.name) {
            Some(id) => id,
            None => return Err(bad_container()),
        };
        let record = SpaceRecord {
            id,
            name: name.to_string(),
            backend: self.backend.kind(),
            guest: Guest::Linux,
            paused_by_person: false,
            binding: None,
            removed_workspace: None,
            lease: Lease::new(now),
            created_at: match orphan.runtime.created_at {
                Some(created_at) => created_at,
                None => now,
            },
            last_active_at: now,
            remote_address: None,
            synced: None,
        };
        let previous = inner.state.clone();
        inner.state.add(record)?;
        self.commit(&mut inner, previous)?;
        inner.orphans.remove(index);
        inner.runtime.insert(id, orphan);
        drop(inner);
        self.bump();
        Ok(id)
    }

    /// Stops an orphan container and keeps it as an orphan.
    pub async fn stop_orphan(self: &Arc<Self>, runtime_id: &str) -> Result<(), CoreError> {
        let id = self.begin_orphan_op(runtime_id)?;
        let runtime_id = runtime_id.to_string();
        let (sender, receiver) = oneshot::channel();
        let hub = Arc::clone(self);
        let runner = Arc::clone(self);
        let joined = tokio::spawn(async move { runner.backend.stop(id).await });
        tokio::spawn(async move {
            let result = match joined.await {
                Ok(result) => result,
                Err(_) => Err(operation_panicked()),
            };
            if let Err(error) = &result {
                crate::daemon::log::operation_failed(error.code);
            }
            let succeeded = result.is_ok();
            {
                let mut inner = hub.lock();
                inner.orphan_ops.remove(&runtime_id);
                touch_op_version(&mut inner, id);
                if succeeded
                    && let Some(orphan) = inner
                        .orphans
                        .iter_mut()
                        .find(|orphan| orphan.runtime.runtime_id == runtime_id)
                {
                    orphan.runtime.power = Power::Stopped;
                }
                drop(inner);
                hub.bump();
            }
            if succeeded {
                hub.refresh().await;
            }
            let _ = sender.send(result);
        });
        match receiver.await {
            Ok(result) => result,
            Err(_) => Err(operation_panicked()),
        }
    }

    /// Deletes an orphan container after an explicit request.
    pub async fn delete_orphan(self: &Arc<Self>, runtime_id: &str) -> Result<(), CoreError> {
        let id = self.begin_orphan_op(runtime_id)?;
        let runtime_id = runtime_id.to_string();
        let (sender, receiver) = oneshot::channel();
        let hub = Arc::clone(self);
        let runner = Arc::clone(self);
        let joined = tokio::spawn(async move { runner.backend.delete(id).await });
        tokio::spawn(async move {
            let result = match joined.await {
                Ok(result) => result,
                Err(_) => Err(operation_panicked()),
            };
            if let Err(error) = &result {
                crate::daemon::log::operation_failed(error.code);
            }
            let succeeded = result.is_ok();
            {
                let mut inner = hub.lock();
                inner.orphan_ops.remove(&runtime_id);
                touch_op_version(&mut inner, id);
                if succeeded {
                    inner
                        .orphans
                        .retain(|orphan| orphan.runtime.runtime_id != runtime_id);
                }
                drop(inner);
                hub.bump();
            }
            if succeeded {
                hub.refresh().await;
            }
            let _ = sender.send(result);
        });
        match receiver.await {
            Ok(result) => result,
            Err(_) => Err(operation_panicked()),
        }
    }

    fn begin_orphan_op(&self, runtime_id: &str) -> Result<SpaceId, CoreError> {
        let mut inner = self.lock();
        ensure_open(&inner)?;
        let id = {
            let orphan = match inner
                .orphans
                .iter()
                .find(|orphan| orphan.runtime.runtime_id == runtime_id)
            {
                Some(orphan) => orphan,
                None => return Err(space_not_found_error()),
            };
            match SpaceId::from_container_name(&orphan.runtime.name) {
                Some(id) => id,
                None => return Err(bad_container()),
            }
        };
        if !inner.orphan_ops.insert(runtime_id.to_string()) {
            return Err(space_busy_error());
        }
        Ok(id)
    }
}

fn bad_container() -> CoreError {
    CoreError::new(
        ErrorCode::InvalidInput,
        "Only containers named pasokon-<id> are supported.",
    )
}
