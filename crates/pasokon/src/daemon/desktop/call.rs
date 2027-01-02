//! Per-call context shared by agent tool handlers.

use std::future::Future;
use std::sync::{Arc, Mutex};

use pasokon_core::{Actor, AgentRef, CallKind, CoreError, SpaceId};
use tokio_util::sync::CancellationToken;

use super::connections::{Connection, Connections};
use super::errors;
use super::input::hands::Hands;
use crate::daemon::Hub;

/// Whether a change waits for the Space's input turn.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Turn {
    /// Wait for running input to finish before starting.
    Take,
    /// Do not take the input turn.
    Skip,
}

pub(crate) struct Call {
    pub(crate) hub: Arc<Hub>,
    pub(crate) connections: Arc<Connections>,
    pub(crate) agent: AgentRef,
    pub(crate) caller_gone: CancellationToken,
    pub(crate) expected_epoch: Option<u64>,
}

impl Call {
    pub(crate) async fn read<T, F, Fut>(&self, id: SpaceId, work: F) -> Result<T, CoreError>
    where
        F: FnOnce(Connection) -> Fut,
        Fut: Future<Output = Result<T, CoreError>>,
    {
        self.read_with_release(id, work, std::future::ready(()))
            .await
    }

    pub(crate) async fn read_with_release<T, F, Fut, R>(
        &self,
        id: SpaceId,
        work: F,
        release: R,
    ) -> Result<T, CoreError>
    where
        F: FnOnce(Connection) -> Fut,
        Fut: Future<Output = Result<T, CoreError>>,
        R: Future<Output = ()>,
    {
        let hub = Arc::clone(&self.hub);
        let connections = Arc::clone(&self.connections);
        let agent = self.agent.clone();
        let caller_gone = self.caller_gone.clone();
        hub.run_call_with_release(
            id,
            Actor::Agent(agent),
            CallKind::Read,
            self.expected_epoch,
            move |_ctx| async move {
                let connection = connections.acquire(id).await?;
                if caller_gone.is_cancelled() {
                    return Err(errors::caller_gone_error());
                }
                work(connection).await
            },
            release,
        )
        .await
    }

    pub(crate) async fn change<T, F, Fut>(
        &self,
        id: SpaceId,
        turn: Turn,
        work: F,
    ) -> Result<T, CoreError>
    where
        F: FnOnce(Connection) -> Fut,
        Fut: Future<Output = Result<T, CoreError>>,
    {
        self.change_with_release(id, turn, work, std::future::ready(()))
            .await
    }

    pub(crate) async fn change_with_release<T, F, Fut, R>(
        &self,
        id: SpaceId,
        turn: Turn,
        work: F,
        release: R,
    ) -> Result<T, CoreError>
    where
        F: FnOnce(Connection) -> Fut,
        Fut: Future<Output = Result<T, CoreError>>,
        R: Future<Output = ()>,
    {
        self.change_with_release_ctx(id, turn, |connection, _| work(connection), release)
            .await
    }

    pub(crate) async fn change_with_release_ctx<T, F, Fut, R>(
        &self,
        id: SpaceId,
        turn: Turn,
        work: F,
        release: R,
    ) -> Result<T, CoreError>
    where
        F: FnOnce(Connection, CancellationToken) -> Fut,
        Fut: Future<Output = Result<T, CoreError>>,
        R: Future<Output = ()>,
    {
        let hub = Arc::clone(&self.hub);
        let connections = Arc::clone(&self.connections);
        let agent = self.agent.clone();
        let caller_gone = self.caller_gone.clone();
        hub.run_call_with_release(
            id,
            Actor::Agent(agent),
            CallKind::Change,
            self.expected_epoch,
            move |context| async move {
                let _turn = match turn {
                    Turn::Take => Some(wait_turn(&connections, id, &caller_gone).await?),
                    Turn::Skip => None,
                };
                let connection = connections.acquire(id).await?;
                if caller_gone.is_cancelled() {
                    return Err(errors::caller_gone_error());
                }
                work(connection, context.cancelled).await
            },
            release,
        )
        .await
    }

    pub(crate) async fn input<T, F, Fut>(&self, id: SpaceId, work: F) -> Result<T, CoreError>
    where
        F: FnOnce(Arc<Hands>) -> Fut,
        Fut: Future<Output = Result<T, CoreError>>,
    {
        let slot: Arc<Mutex<Option<Arc<Hands>>>> = Arc::new(Mutex::new(None));
        let release_slot = Arc::clone(&slot);
        let release = async move {
            let hands = {
                let guard = match release_slot.lock() {
                    Ok(guard) => guard,
                    Err(poisoned) => poisoned.into_inner(),
                };
                guard.clone()
            };
            if let Some(hands) = hands {
                hands.release().await;
            }
        };
        let hub = Arc::clone(&self.hub);
        let connections = Arc::clone(&self.connections);
        let agent = self.agent.clone();
        let caller_gone = self.caller_gone.clone();
        let release_limit = self.connections.timeouts().release;
        hub.run_call_with_release(
            id,
            Actor::Agent(agent),
            CallKind::Change,
            self.expected_epoch,
            move |context| {
                let connections = Arc::clone(&connections);
                let caller_gone = caller_gone.clone();
                let work_slot = Arc::clone(&slot);
                async move {
                    let turn = wait_turn(&connections, id, &caller_gone).await?;
                    let connection = connections.acquire(id).await?;
                    let hands = Arc::new(Hands::new(
                        connection,
                        turn,
                        context.cancelled.clone(),
                        caller_gone,
                    ));
                    {
                        let mut guard = match work_slot.lock() {
                            Ok(guard) => guard,
                            Err(poisoned) => poisoned.into_inner(),
                        };
                        *guard = Some(Arc::clone(&hands));
                    }
                    let result = work(Arc::clone(&hands)).await;
                    let _ = tokio::time::timeout(release_limit, hands.release()).await;
                    result
                }
            },
            release,
        )
        .await
    }
}

async fn wait_turn(
    connections: &Connections,
    id: SpaceId,
    caller_gone: &CancellationToken,
) -> Result<tokio::sync::OwnedMutexGuard<()>, CoreError> {
    tokio::select! {
        biased;
        _ = caller_gone.cancelled() => Err(errors::caller_gone_error()),
        turn = connections.turn(id) => Ok(turn),
    }
}
