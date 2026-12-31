//! Held input tracking, step execution and release for one call.

use std::sync::Arc;

use cua_spacesd_client::pb;
use cua_spacesd_client::pb::keyboard_request::Action as KeyboardAction;
use cua_spacesd_client::pb::pointer_request::Action as PointerAction;
use pasokon_core::CoreError;
use tokio_util::sync::CancellationToken;

use super::super::connections::{AbortOnDrop, Connection};
use super::super::errors;
use super::super::viewer::Shown;
use super::actions::{Held, Input, changes};
use super::held::lift_all_until;

struct State {
    held: Vec<Held>,
    ready: bool,
}

#[derive(Clone)]
pub(crate) struct Hands {
    connection: Connection,
    cancelled: CancellationToken,
    caller_gone: CancellationToken,
    state: Arc<tokio::sync::Mutex<State>>,
    _turn: Arc<tokio::sync::OwnedMutexGuard<()>>,
}

impl Hands {
    pub(crate) fn new(
        connection: Connection,
        turn: tokio::sync::OwnedMutexGuard<()>,
        cancelled: CancellationToken,
        caller_gone: CancellationToken,
    ) -> Self {
        Self {
            connection,
            cancelled,
            caller_gone,
            state: Arc::new(tokio::sync::Mutex::new(State {
                held: Vec::new(),
                ready: false,
            })),
            _turn: Arc::new(turn),
        }
    }

    pub(crate) async fn step(&self, input: Input) -> Result<(), CoreError> {
        self.run_step(input, None).await
    }

    pub(crate) async fn step_shown(&self, input: Input, shown: Shown) -> Result<(), CoreError> {
        self.run_step(input, Some(shown)).await
    }

    async fn run_step(&self, input: Input, shown: Option<Shown>) -> Result<(), CoreError> {
        if self.refused() {
            return Err(self.refused_error());
        }
        let hands = self.clone();
        match tokio::spawn(async move { hands.step_inner(input, shown).await }).await {
            Ok(result) => result,
            Err(_) => Err(errors::desktop_failed()),
        }
    }

    pub(crate) async fn release(&self) {
        let hands = self.clone();
        let join = tokio::spawn(async move { hands.release_inner().await });
        let mut abort = AbortOnDrop::new(&join);
        let _ = join.await;
        abort.disarm();
    }

    fn refused(&self) -> bool {
        self.cancelled.is_cancelled() || self.caller_gone.is_cancelled()
    }

    fn refused_error(&self) -> CoreError {
        if self.caller_gone.is_cancelled() {
            errors::caller_gone_error()
        } else {
            CoreError::new(
                pasokon_core::ErrorCode::SpaceNotRunning,
                "The call was cancelled.",
            )
        }
    }

    async fn step_inner(&self, input: Input, shown: Option<Shown>) -> Result<(), CoreError> {
        let mut state = self.state.lock().await;
        if self.refused() {
            return Err(self.refused_error());
        }
        if !state.ready {
            if self.connection.needs_reset() {
                self.reset().await?;
            }
            self.connection.require_reset();
            state.ready = true;
        }
        if self.refused() {
            return Err(self.refused_error());
        }
        let (presses, releases) = changes(&input);
        let space = self.connection.space_id();
        let record = self.connection.connections().held();
        for item in presses {
            if !state.held.contains(&item) {
                state.held.push(item.clone());
            }
            record.add(space, item);
        }
        if let Some(shown) = shown {
            self.connection.connections().viewers().show(space, shown);
        }
        self.send(&input).await?;
        for item in releases {
            state.held.retain(|existing| existing != &item);
            record.remove(space, &item);
        }
        Ok(())
    }

    async fn reset(&self) -> Result<(), CoreError> {
        let record = self.connection.connections().held();
        lift_all_until(&self.connection, record, &[], || {
            if self.refused() {
                Some(self.refused_error())
            } else {
                None
            }
        })
        .await
    }

    async fn send(&self, input: &Input) -> Result<(), CoreError> {
        let limit = self.connection.timeouts().request;
        match input {
            Input::Pointer(action) => self
                .connection
                .request(limit, || {
                    self.connection.client().pointer(None, action.clone())
                })
                .await
                .map(|_| ()),
            Input::Keyboard(action) => self
                .connection
                .request(limit, || {
                    self.connection.client().keyboard(None, action.clone())
                })
                .await
                .map(|_| ()),
        }
    }

    async fn release_inner(&self) {
        let mut state = self.state.lock().await;
        let current = state.held.clone();
        let limit = self.connection.timeouts().request;
        let mut failed = false;
        for item in current.into_iter().rev() {
            let result = self.send_release(&item, limit).await;
            match result {
                Ok(()) => {
                    if let Some(index) = state.held.iter().rposition(|existing| existing == &item) {
                        state.held.remove(index);
                    }
                    self.connection
                        .connections()
                        .held()
                        .remove(self.connection.space_id(), &item);
                }
                Err(_) => failed = true,
            }
        }
        if state.ready && state.held.is_empty() && !failed {
            self.connection.reset_done();
        }
    }

    async fn send_release(&self, item: &Held, limit: std::time::Duration) -> Result<(), CoreError> {
        #[cfg(feature = "testing")]
        if self.connection.take_fail_release() {
            return Err(errors::desktop_failed());
        }
        match item {
            Held::Button(button) => {
                let action = PointerAction::Up(pb::PointerUp {
                    position: None,
                    button: *button,
                });
                self.connection
                    .request(limit, || self.connection.client().pointer(None, action))
                    .await
                    .map(|_| ())
            }
            Held::Key(key) => {
                let action = KeyboardAction::Up(pb::KeyboardUp {
                    key: Some(key.clone()),
                });
                self.connection
                    .request(limit, || self.connection.client().keyboard(None, action))
                    .await
                    .map(|_| ())
            }
        }
    }
}
