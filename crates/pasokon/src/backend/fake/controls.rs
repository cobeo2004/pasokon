//! Control helpers for the fake backend: calls, failures and create holds.

use std::sync::Arc;
use std::time::Duration;

use cua_spacesd_client::SpacesdClient;
use pasokon_core::{CoreError, SpaceId};
use tokio::sync::Notify;

use crate::backend::types::SpaceLogs;

use super::fake_backend::FakeBackend;
use super::state::{State, cancelled};

/// An operation that `fail_next` can make fail once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Op {
    /// `list`.
    List,
    /// `memory`.
    Memory,
    /// `create`.
    Create,
    /// `cancel_create`.
    CancelCreate,
    /// `start`.
    Start,
    /// `pause`.
    Pause,
    /// `stop`.
    Stop,
    /// `delete`.
    Delete,
    /// `connect`.
    Connect,
    /// `logs`.
    Logs,
    /// `set_host_port`.
    SetHostPort,
}

/// One call made to the fake backend: an operation and an optional Space id.
pub type Call = (Op, Option<SpaceId>);

/// A guard that holds the next `set_host_port` call until dropped.
pub struct SetHostPortHoldGuard {
    state: Arc<std::sync::Mutex<State>>,
    notify: Arc<Notify>,
    hold: u64,
}

impl SetHostPortHoldGuard {
    /// Releases the held call so it continues.
    pub fn release(self) {
        drop(self);
    }
}

impl Drop for SetHostPortHoldGuard {
    fn drop(&mut self) {
        {
            let mut state = State::lock_of(&self.state);
            if state.port_hold == Some(self.hold) {
                state.port_hold = None;
            }
        }
        self.notify.notify_waiters();
        self.notify.notify_one();
    }
}

/// A guard that holds the next create after `Creating` until released or cancelled.
pub struct CreateHoldGuard {
    state: Arc<std::sync::Mutex<State>>,
    notify: Arc<Notify>,
    hold: u64,
}

impl CreateHoldGuard {
    /// Releases the held create so it continues.
    pub fn release(self) {
        drop(self);
    }
}

impl Drop for CreateHoldGuard {
    fn drop(&mut self) {
        {
            let mut state = State::lock_of(&self.state);
            if state.hold == Some(self.hold) {
                state.hold = None;
            }
        }
        self.notify.notify_waiters();
        self.notify.notify_one();
    }
}

impl FakeBackend {
    /// Adds a ready-made or orphan runtime without a client.
    pub fn add(&self, space: crate::backend::types::SpaceRuntime) {
        self.lock().spaces.push(super::state::SpaceEntry {
            runtime: space.runtime,
            memory_mb: space.memory_mb,
            host_port: None,
        });
    }

    /// Makes the next start wait this long before it asks the backend.
    pub fn delay_next_start(&self, delay: Duration) {
        self.lock().start_delay_ms = delay.as_millis() as u64;
    }

    /// Makes the next call of `op` fail with `error`.
    pub fn fail_next(&self, op: Op, error: CoreError) {
        self.lock().fail.entry(op).or_default().push_back(error);
    }

    /// Makes the next call of `op` panic once.
    pub fn panic_next(&self, op: Op) {
        *self.lock().panics.entry(op).or_insert(0) += 1;
    }

    /// Makes creates wait after `Creating` until the guard is released or cancelled.
    pub fn hold_create(&self) -> CreateHoldGuard {
        let hold = {
            let mut state = self.lock();
            let hold = state.next_hold;
            state.next_hold = state.next_hold.wrapping_add(1);
            state.hold = Some(hold);
            hold
        };
        CreateHoldGuard {
            state: self.state.clone(),
            notify: self.notify.clone(),
            hold,
        }
    }

    /// Holds the next `set_host_port` call until the guard is dropped.
    pub fn hold_set_host_port(&self) -> SetHostPortHoldGuard {
        let hold = {
            let mut state = self.lock();
            let hold = state.next_port_hold;
            state.next_port_hold = state.next_port_hold.wrapping_add(1);
            state.port_hold = Some(hold);
            hold
        };
        SetHostPortHoldGuard {
            state: self.state.clone(),
            notify: self.notify.clone(),
            hold,
        }
    }

    /// Returns the host port setting kept for a Space.
    pub fn host_port(&self, id: SpaceId) -> Option<u16> {
        let state = self.lock();
        state
            .spaces
            .iter()
            .find(|entry| entry.runtime.name == id.container_name())
            .and_then(|entry| entry.host_port)
    }

    /// Returns every `set_host_port` call's Space and port, oldest first.
    pub fn host_port_calls(&self) -> Vec<(SpaceId, Option<u16>)> {
        self.lock().host_port_calls.clone()
    }

    /// Sets the client `connect` returns for a Space.
    pub fn set_client(&self, id: SpaceId, client: SpacesdClient) {
        self.lock().clients.insert(id, client);
    }

    /// Sets the answer `logs` returns for a Space.
    pub fn set_logs(&self, id: SpaceId, logs: SpaceLogs) {
        self.lock().logs.insert(id, logs);
    }

    /// Returns the calls made so far, oldest first.
    pub fn calls(&self) -> Vec<Call> {
        self.lock().calls.clone()
    }

    pub(super) async fn wait_port_hold(&self, held: Option<u64>) {
        let Some(held) = held else {
            return;
        };
        loop {
            let notified = self.notify.notified();
            {
                let state = self.lock();
                if state.port_hold != Some(held) {
                    return;
                }
            }
            notified.await;
        }
    }

    pub(super) async fn wait_hold(&self, id: SpaceId, held: Option<u64>) -> Result<(), CoreError> {
        let Some(held) = held else {
            return Ok(());
        };
        loop {
            let notified = self.notify.notified();
            {
                let mut state = self.lock();
                if state.take_cancelled(id) {
                    return Err(cancelled());
                }
                if state.hold != Some(held) {
                    return Ok(());
                }
            }
            notified.await;
        }
    }
}
