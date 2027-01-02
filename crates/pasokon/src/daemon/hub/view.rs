//! Building the read-only snapshot of the hub.

use pasokon_core::{CoreError, Power, SpaceId};

use super::remote::is_remote;
use super::state::Hub;
use super::types::space_not_running_error;
use super::types::{
    BindingView, HubSnapshot, LeaseView, SpaceStatus, SpaceView, missing_desktop_message,
};

/// Whether a Space can be watched or has ended.
pub(crate) enum ViewerSpace {
    Running,
    Stopped,
    Closing,
}

impl Hub {
    /// Refuses a viewer unless the Space is running with no operation.
    pub(crate) fn viewer_admit(&self, id: SpaceId) -> Result<(), CoreError> {
        match self.viewer_space_status(id) {
            ViewerSpace::Running => Ok(()),
            ViewerSpace::Stopped | ViewerSpace::Closing => Err(space_not_running_error()),
        }
    }

    /// Reports whether a Space is still running and the daemon still open.
    pub(crate) fn viewer_space_status(&self, id: SpaceId) -> ViewerSpace {
        let inner = self.lock();
        if inner.closing {
            return ViewerSpace::Closing;
        }
        let running = inner.state.spaces.contains_key(&id)
            && !inner.ops.contains_key(&id)
            && inner
                .runtime
                .get(&id)
                .is_some_and(|runtime| runtime.runtime.power == Power::Running);
        if running {
            ViewerSpace::Running
        } else {
            ViewerSpace::Stopped
        }
    }

    /// Returns the bound workspace folder of a Space, if any.
    pub fn workspace_path(&self, id: SpaceId) -> Option<String> {
        let inner = self.lock();
        inner
            .state
            .spaces
            .get(&id)
            .and_then(|record| record.binding.as_ref().map(|binding| binding.path.clone()))
    }

    /// Returns the bound workspace id of a Space, if any.
    pub fn workspace_id(&self, id: SpaceId) -> Option<String> {
        let inner = self.lock();
        inner.state.spaces.get(&id).and_then(|record| {
            record
                .binding
                .as_ref()
                .map(|binding| binding.workspace_id.clone())
        })
    }

    /// Resolves which Space an explicit id, environment id or folder refers to.
    pub fn resolve(
        &self,
        explicit: Option<&str>,
        env: Option<&str>,
        cwd: Option<&str>,
    ) -> Result<SpaceId, CoreError> {
        let inner = self.lock();
        inner.state.resolve(explicit, env, cwd)
    }

    /// Returns a consistent snapshot of every Space and orphan.
    pub fn snapshot(&self) -> HubSnapshot {
        let inner = self.lock();
        let now = self.now();
        let mut spaces = Vec::new();
        let mut running = 0u32;
        for (id, record) in &inner.state.spaces {
            let remote = is_remote(record);
            if !remote
                && inner
                    .runtime
                    .get(id)
                    .is_some_and(|runtime| runtime.runtime.power == Power::Running)
            {
                running = running.saturating_add(1);
            }
            let status = if let Some(op) = inner.ops.get(id) {
                SpaceStatus::Busy {
                    op: op.kind,
                    detail: op.detail,
                }
            } else if remote {
                match inner.runtime.get(id) {
                    Some(runtime) if runtime.runtime.power == Power::Running => {
                        SpaceStatus::Running
                    }
                    _ => SpaceStatus::Failed {
                        message: self.remotes.trouble_text(*id).to_string(),
                    },
                }
            } else if let Some(message) = inner.failures.get(id) {
                SpaceStatus::Failed {
                    message: message.clone(),
                }
            } else if let Some(runtime) = inner.runtime.get(id) {
                match runtime.runtime.power {
                    Power::Running => SpaceStatus::Running,
                    Power::Paused => SpaceStatus::Paused {
                        by_person: record.paused_by_person,
                    },
                    Power::Stopped => SpaceStatus::Stopped,
                }
            } else if !inner.listed_once {
                SpaceStatus::Failed {
                    message: "Docker could not be checked yet.".to_string(),
                }
            } else {
                SpaceStatus::Failed {
                    message: missing_desktop_message().to_string(),
                }
            };
            let binding = record.binding.as_ref().map(|binding| BindingView {
                workspace_id: binding.workspace_id.clone(),
                name: binding.name.clone(),
                path: binding.path.clone(),
            });
            let lease = LeaseView {
                owner: record.lease.owner(),
                epoch: record.lease.epoch(),
                since: record.lease.since(),
                request: record.lease.request().cloned(),
                last_agent: record.lease.last_agent().cloned(),
                pen_holder: record.lease.pen_holder(now).map(str::to_string),
            };
            let memory_mb = if remote {
                0
            } else {
                inner
                    .runtime
                    .get(id)
                    .map_or(inner.limits.memory_mb, |runtime| runtime.memory_mb)
            };
            let project = super::project_view::snapshot(&inner, *id, record);
            let host_port = inner.ports.get(id).map(|entry| entry.port);
            spaces.push(SpaceView {
                id: *id,
                name: record.name.clone(),
                backend: record.backend,
                guest: record.guest,
                binding,
                removed_workspace: record.removed_workspace.clone(),
                lease,
                status,
                last_active_at: record.last_active_at,
                memory_mb,
                project,
                host_port,
            });
        }
        let orphans = inner
            .orphans
            .iter()
            .map(|orphan| orphan.runtime.clone())
            .collect();
        HubSnapshot {
            spaces,
            orphans,
            running,
            max_running: inner.limits.max_running,
            backend_error: inner.backend_error.clone(),
            state_set_aside: inner.state_set_aside,
        }
    }
}
