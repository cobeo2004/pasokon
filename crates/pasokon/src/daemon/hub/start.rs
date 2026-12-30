//! Starting Spaces.

use std::sync::Arc;

use pasokon_core::{CoreError, Power, SpaceId};
use tokio::sync::oneshot;

use super::state::{Hub, OpEnd, OpState, touch_op_version};
use super::types::{
    Operation, OperationHandle, operation_panicked, space_busy_error, space_not_found_error,
};

impl Hub {
    pub async fn start(self: &Arc<Self>, id: SpaceId) -> Result<OperationHandle, CoreError> {
        {
            let mut inner = self.lock();
            if !inner.state.spaces.contains_key(&id) {
                return Err(space_not_found_error());
            }
            if inner.ops.contains_key(&id) {
                return Err(space_busy_error());
            }
            let power = inner.runtime.get(&id).map(|runtime| runtime.runtime.power);
            if power == Some(Power::Running) {
                drop(inner);
                return Ok(self.completed_handle(id));
            }
            inner.ops.insert(
                id,
                OpState {
                    kind: Operation::Start,
                    detail: None,
                    by_person: false,
                },
            );
            touch_op_version(&mut inner, id);
            drop(inner);
            self.bump();
        }
        let (handle, sender) = self.op_channel(id);
        let (verdict_sender, verdict_receiver) = oneshot::channel();
        self.spawn_watched(id, sender, move |hub| async move {
            hub.start_body(id, verdict_sender).await
        });
        match verdict_receiver.await {
            Ok(Ok(())) => Ok(handle),
            Ok(Err(error)) => Err(error),
            Err(_) => Err(operation_panicked()),
        }
    }

    async fn start_body(
        self: Arc<Self>,
        id: SpaceId,
        verdict: oneshot::Sender<Result<(), CoreError>>,
    ) -> OpEnd {
        if let Err(error) = self.reserve_start(id).await {
            {
                let mut inner = self.lock();
                inner.ops.remove(&id);
                touch_op_version(&mut inner, id);
                drop(inner);
                self.bump();
            }
            self.refresh().await;
            let _ = verdict.send(Err(error.clone()));
            return OpEnd::Quiet(Err(error));
        }
        let cleared = {
            let mut inner = self.lock();
            let paused = inner
                .state
                .spaces
                .get(&id)
                .is_some_and(|record| record.paused_by_person);
            if paused {
                let previous = inner.state.clone();
                if let Some(record) = inner.state.spaces.get_mut(&id) {
                    record.paused_by_person = false;
                }
                self.commit(&mut inner, previous)
            } else {
                Ok(())
            }
        };
        if let Err(error) = cleared {
            self.release_start(id).await;
            {
                let mut inner = self.lock();
                inner.ops.remove(&id);
                touch_op_version(&mut inner, id);
                drop(inner);
                self.bump();
            }
            let _ = verdict.send(Err(error.clone()));
            return OpEnd::Quiet(Err(error));
        }
        let _ = verdict.send(Ok(()));
        let started = self.backend.start(id).await;
        self.release_start(id).await;
        match started {
            Ok(()) => {
                let mut inner = self.lock();
                if let Some(runtime) = inner.runtime.get_mut(&id) {
                    runtime.runtime.power = Power::Running;
                }
                touch_op_version(&mut inner, id);
                drop(inner);
                OpEnd::Finish(Ok(()))
            }
            Err(error) => OpEnd::Finish(Err(error)),
        }
    }
}
