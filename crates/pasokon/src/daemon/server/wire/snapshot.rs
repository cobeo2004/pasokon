//! Snapshot JSON conversion from hub view types.

use pasokon_core::{Backend, Guest, Power};
use serde::Serialize;

use crate::backend::CreatePhase;
use crate::daemon::server::wire::lease::{self, LeaseWire};
use crate::daemon::server::wire::project;
use crate::daemon::{HubSnapshot, Operation, SpaceStatus};

#[derive(Serialize)]
pub(crate) struct SnapshotResponse {
    pub version: u64,
    pub snapshot: SnapshotWire,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SnapshotWire {
    spaces: Vec<SpaceWire>,
    orphans: Vec<OrphanWire>,
    running: u32,
    max_running: u32,
    backend_error: Option<String>,
    state_set_aside: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SpaceWire {
    id: String,
    name: String,
    backend: Backend,
    guest: Guest,
    workspace: Option<WorkspaceRef>,
    removed_workspace: Option<String>,
    status: StatusWire,
    lease: LeaseWire,
    last_active_at: u64,
    memory_mb: u64,
    project: project::ProjectWire,
    host_port: Option<u16>,
}

#[derive(Serialize)]
struct WorkspaceRef {
    id: String,
    name: String,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum StatusWire {
    Running,
    Suspended {
        why: &'static str,
    },
    Stopped,
    Busy {
        op: &'static str,
        detail: Option<ProgressWire>,
    },
    Failed {
        message: String,
    },
}

#[derive(Serialize)]
pub(crate) struct ProgressWire {
    phase: &'static str,
    fraction: Option<f64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OrphanWire {
    runtime_id: String,
    name: String,
    power: Power,
    created_at: Option<u64>,
}

pub(crate) fn response(version: u64, snapshot: &HubSnapshot) -> SnapshotResponse {
    SnapshotResponse {
        version,
        snapshot: SnapshotWire {
            spaces: snapshot
                .spaces
                .iter()
                .map(|space| SpaceWire {
                    id: space.id.to_string(),
                    name: space.name.clone(),
                    backend: space.backend,
                    guest: space.guest,
                    workspace: space.binding.as_ref().map(|binding| WorkspaceRef {
                        id: binding.workspace_id.clone(),
                        name: binding.name.clone(),
                    }),
                    removed_workspace: space.removed_workspace.clone(),
                    status: status(&space.status),
                    lease: lease::from_view(&space.lease),
                    last_active_at: space.last_active_at,
                    memory_mb: space.memory_mb,
                    project: project::wire(&space.project),
                    host_port: space.host_port,
                })
                .collect(),
            orphans: snapshot
                .orphans
                .iter()
                .map(|orphan| OrphanWire {
                    runtime_id: orphan.runtime_id.clone(),
                    name: orphan.name.clone(),
                    power: orphan.power,
                    created_at: orphan.created_at,
                })
                .collect(),
            running: snapshot.running,
            max_running: snapshot.max_running,
            backend_error: snapshot.backend_error.clone(),
            state_set_aside: snapshot.state_set_aside,
        },
    }
}

pub(crate) fn status(status: &SpaceStatus) -> StatusWire {
    match status {
        SpaceStatus::Running => StatusWire::Running,
        SpaceStatus::Paused { by_person } => StatusWire::Suspended {
            why: if *by_person { "person" } else { "idle" },
        },
        SpaceStatus::Stopped => StatusWire::Stopped,
        SpaceStatus::Busy { op, detail } => StatusWire::Busy {
            op: op_name(*op),
            detail: detail.map(|progress| ProgressWire {
                phase: phase_name(progress.phase),
                fraction: progress.fraction,
            }),
        },
        SpaceStatus::Failed { message } => StatusWire::Failed {
            message: message.clone(),
        },
    }
}

fn op_name(op: Operation) -> &'static str {
    op.name()
}

fn phase_name(phase: CreatePhase) -> &'static str {
    match phase {
        CreatePhase::Preparing => "preparing",
        CreatePhase::Pulling => "pulling",
        CreatePhase::Creating => "creating",
        CreatePhase::Booting => "booting",
        CreatePhase::WaitingForServices => "waiting_for_services",
        CreatePhase::Connecting => "connecting",
        CreatePhase::Ready => "ready",
    }
}
