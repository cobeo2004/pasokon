//! Cancelling creates and their clean-up.

use std::sync::Arc;
use std::time::Duration;

use pasokon_core::{CoreError, ErrorCode, SpaceId};
use tokio::sync::oneshot;

use crate::backend::SpaceRuntime;

use super::state::{Hub, touch_op_version};
use super::types::{Operation, cancelled_create_error, operation_panicked, space_not_found_error};

impl Hub {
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
        let mut receiver = self.changes.subscribe();
        loop {
            let _ = *receiver.borrow_and_update();
            let still_creating = {
                let inner = self.lock();
                inner
                    .ops
                    .get(&id)
                    .is_some_and(|op| op.kind == Operation::Create)
            };
            if !still_creating {
                break;
            }
            let _ = self.backend.cancel_create(id).await;
            let retry_at = tokio::time::Instant::now() + Duration::from_millis(250);
            loop {
                let _ = *receiver.borrow_and_update();
                let still_creating = {
                    let inner = self.lock();
                    inner
                        .ops
                        .get(&id)
                        .is_some_and(|op| op.kind == Operation::Create)
                };
                if !still_creating {
                    return self.cancel_result(id);
                }
                if tokio::time::Instant::now() >= retry_at {
                    break;
                }
                tokio::select! {
                    changed = receiver.changed() => {
                        if changed.is_err() {
                            break;
                        }
                    }
                    _ = tokio::time::sleep_until(retry_at) => {}
                }
            }
        }
        self.cancel_result(id)
    }

    fn cancel_result(&self, id: SpaceId) -> Result<(), CoreError> {
        let inner = self.lock();
        match inner.cancel_errors.get(&id) {
            Some(error) => Err(error.clone()),
            None => Ok(()),
        }
    }

    pub(crate) async fn finish_cancelled_create(
        self: &Arc<Self>,
        id: SpaceId,
        outcome: Result<SpaceRuntime, CoreError>,
        sender: oneshot::Sender<Result<(), CoreError>>,
    ) {
        drop(outcome);
        let delete_result = match self.backend.delete(id).await {
            Ok(()) => Ok(()),
            Err(error) if error.code == ErrorCode::SpaceNotFound => Ok(()),
            Err(error) => Err(error),
        };
        let result = {
            let mut inner = self.lock();
            inner.ops.remove(&id);
            inner.cancelled_creates.remove(&id);
            touch_op_version(&mut inner, id);
            match delete_result {
                Ok(()) => {
                    let previous = inner.state.clone();
                    if inner.state.remove(id).is_ok() {
                        if let Err(error) = self.commit(&mut inner, previous) {
                            inner.failures.insert(id, error.message.clone());
                            inner.cancel_errors.insert(id, error.clone());
                            Err(error)
                        } else {
                            inner.failures.remove(&id);
                            inner.cancel_errors.remove(&id);
                            inner.runtime.remove(&id);
                            Err(cancelled_create_error())
                        }
                    } else {
                        inner.failures.remove(&id);
                        inner.cancel_errors.remove(&id);
                        Err(cancelled_create_error())
                    }
                }
                Err(error) => {
                    inner.failures.insert(id, error.message.clone());
                    inner.cancel_errors.insert(id, error.clone());
                    Err(error)
                }
            }
        };
        self.bump();
        self.refresh().await;
        let _ = sender.send(result);
    }

    pub(crate) fn remove_provisional(&self, id: SpaceId) {
        let mut inner = self.lock();
        let _ = inner.state.remove(id);
        inner.ops.remove(&id);
        inner.cancelled_creates.remove(&id);
        inner.runtime.remove(&id);
        touch_op_version(&mut inner, id);
        inner.dirty = true;
        let _ = self.persist(&mut inner);
        drop(inner);
        self.bump();
    }

    pub(crate) async fn abort_create_panicked(&self, id: SpaceId, serial: u64) {
        let owns = {
            let inner = self.lock();
            inner.ops.get(&id).is_some_and(|op| op.serial == serial)
        };
        if !owns {
            return;
        }
        self.release_start(id).await;
        let error = operation_panicked();
        let mut removed = false;
        {
            let mut inner = self.lock();
            if inner.ops.get(&id).is_some_and(|op| op.serial == serial) {
                removed = true;
                inner.ops.remove(&id);
                if inner.cancelled_creates.remove(&id) {
                    inner.cancel_errors.insert(id, error.clone());
                }
                inner.failures.insert(id, error.message.clone());
                touch_op_version(&mut inner, id);
                let _ = self.persist(&mut inner);
            }
        }
        if removed {
            self.bump();
            self.refresh().await;
        }
    }
}
