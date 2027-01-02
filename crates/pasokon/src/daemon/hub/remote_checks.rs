//! Background checks and start for remote computers.

use std::sync::Arc;

use pasokon_core::{CoreError, Power, SpaceId};

use crate::daemon::gate::cancel_calls_locked;
use crate::remote::{self, Trouble, limits};

use super::remote::{is_remote, remote_runtime};
use super::state::{Hub, Inner, OpEnd, touch_op_version};
use super::types::space_not_running_error;

struct Captured {
    token: remote::RemoteToken,
    saved: String,
    op_version: u64,
    misses: u8,
}

impl Hub {
    /// Runs one background capability check for a remote computer.
    pub(crate) async fn check_remote(&self, id: SpaceId) {
        let Some((captured, input)) = self.capture_check(id) else {
            return;
        };
        let limit = match &input.probe {
            Some(_) => limits::check_limit(),
            None => limits::first_check_limit(),
        };
        let check = async {
            let client = match input.probe {
                Some(client) => client,
                None => {
                    let client = remote::connect(&input.endpoint, &input.token).await?;
                    if self.remote_current(id, &captured) {
                        self.remotes.set_probe(id, &input.token, client.clone());
                    }
                    client
                }
            };
            client
                .refresh_capabilities()
                .await
                .map_err(|error| Trouble::from_cua(&error))?;
            Ok(())
        };
        let result = match tokio::time::timeout(limit, check).await {
            Ok(result) => result,
            Err(_) => Err(Trouble::NotAnswering),
        };
        self.finish_remote_check(id, &captured, result);
    }

    fn capture_check(&self, id: SpaceId) -> Option<(Captured, remote::CheckInput)> {
        let inner = self.lock();
        if inner.closing || inner.ops.contains_key(&id) {
            return None;
        }
        let record = inner.state.spaces.get(&id)?;
        if !is_remote(record) {
            return None;
        }
        let saved = record.remote_address.as_ref()?.expose().to_string();
        let input = self.remotes.check_input(id)?;
        let op_version = inner.op_versions.get(&id).copied().unwrap_or(0);
        let captured = Captured {
            token: input.token.clone(),
            saved,
            op_version,
            misses: input.misses,
        };
        Some((captured, input))
    }

    fn remote_current(&self, id: SpaceId, captured: &Captured) -> bool {
        let inner = self.lock();
        still_current(&inner, self, id, captured)
    }

    fn finish_remote_check(&self, id: SpaceId, captured: &Captured, result: Result<(), Trouble>) {
        let mut inner = self.lock();
        if !still_current(&inner, self, id, captured) {
            return;
        }
        match result {
            Ok(()) => {
                if self
                    .remotes
                    .mark_success(id, &captured.token, captured.misses)
                {
                    let running = inner
                        .runtime
                        .get(&id)
                        .is_some_and(|runtime| runtime.runtime.power == Power::Running);
                    if !running {
                        let now = self.now();
                        inner.runtime.insert(id, remote_runtime(id, now));
                        inner.failures.remove(&id);
                        touch_op_version(&mut inner, id);
                        drop(inner);
                        self.bump();
                    }
                }
            }
            Err(trouble) => {
                let Some((act, changed)) =
                    self.remotes
                        .mark_failure(id, &captured.token, trouble, captured.misses)
                else {
                    return;
                };
                if !act {
                    return;
                }
                let had_runtime = inner.runtime.contains_key(&id);
                let had_calls = inner.calls.values().any(|call| call.space_id == id);
                if !(changed || had_runtime || had_calls) {
                    return;
                }
                inner.runtime.remove(&id);
                cancel_calls_locked(&mut inner, id, &space_not_running_error());
                touch_op_version(&mut inner, id);
                drop(inner);
                self.bump();
            }
        }
    }

    /// Runs one Start operation for a remote computer without the start gate.
    pub(crate) async fn remote_start_body(self: Arc<Self>, id: SpaceId, serial: u64) -> OpEnd {
        let captured = {
            let inner = self.lock();
            let saved = inner
                .state
                .spaces
                .get(&id)
                .and_then(|record| record.remote_address.as_ref())
                .map(|address| address.expose().to_string());
            let input = self.remotes.check_input(id);
            let op_version = inner.op_versions.get(&id).copied().unwrap_or(0);
            match (saved, input) {
                (Some(saved), Some(input)) => Some((saved, input, op_version)),
                _ => None,
            }
        };
        let Some((saved, input, op_version)) = captured else {
            return OpEnd::Finish(Err(self.remotes.without_token(id).error()));
        };
        let outcome = remote::check_new(&input.endpoint, &input.token).await;
        let mut inner = self.lock();
        if !inner.ops.get(&id).is_some_and(|op| op.serial == serial) {
            return OpEnd::Quiet(Err(CoreError::new(
                pasokon_core::ErrorCode::SpaceBusy,
                "The space is busy.",
            )));
        }
        let current = inner.state.spaces.get(&id).is_some_and(|record| {
            is_remote(record)
                && record
                    .remote_address
                    .as_ref()
                    .is_some_and(|address| address.expose() == saved)
        }) && inner.op_versions.get(&id).copied().unwrap_or(0) == op_version
            && self.remotes.token_matches(id, &input.token);
        if !current {
            return OpEnd::Finish(Err(Trouble::NotAnswering.error()));
        }
        match outcome {
            Ok((_guest, client)) => {
                self.remotes.set_probe(id, &input.token, client);
                self.remotes.mark_ok(id, &input.token);
                let now = self.now();
                inner.runtime.insert(id, remote_runtime(id, now));
                inner.failures.remove(&id);
                touch_op_version(&mut inner, id);
                OpEnd::Finish(Ok(()))
            }
            Err(trouble) => {
                self.remotes.set_trouble(id, trouble);
                OpEnd::Finish(Err(trouble.error()))
            }
        }
    }
}

fn still_current(inner: &Inner, hub: &Hub, id: SpaceId, captured: &Captured) -> bool {
    let Some(record) = inner.state.spaces.get(&id) else {
        return false;
    };
    let same_record = is_remote(record)
        && record
            .remote_address
            .as_ref()
            .is_some_and(|address| address.expose() == captured.saved);
    let version = inner.op_versions.get(&id).copied().unwrap_or(0);
    same_record && version == captured.op_version && hub.remotes.token_matches(id, &captured.token)
}
