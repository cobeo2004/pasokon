//! The project part of one Space in the snapshot JSON.

use std::fmt;

use serde::Serialize;

use crate::daemon::hub::{
    FailureSnapshot, JobView, ManifestView, ProjectSnapshot, ServerView, SyncedView,
};

#[derive(Serialize)]
pub(crate) struct ProjectWire {
    synced: Option<SyncedWire>,
    manifest: Option<ManifestWire>,
    job: Option<JobWire>,
    ready: bool,
    server: Option<ServerWire>,
    failure: Option<FailureWire>,
}

#[derive(Serialize)]
struct SyncedWire {
    workspace: WorkspaceRef,
    at: u64,
    files: u64,
    bytes: u64,
}

#[derive(Serialize)]
struct WorkspaceRef {
    id: String,
    name: String,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum ManifestWire {
    None,
    Ok {
        #[serde(rename = "previewPort")]
        preview_port: Option<u32>,
        start: bool,
    },
    Invalid {
        details: Vec<String>,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct JobWire {
    step: &'static str,
    by: &'static str,
    started_at: u64,
    done: Option<u64>,
    total: Option<u64>,
}

#[derive(Serialize)]
struct ServerWire {
    state: &'static str,
    url: Option<String>,
}

#[derive(Serialize)]
struct FailureWire {
    code: &'static str,
    message: String,
    details: Vec<String>,
    output: bool,
}

pub(crate) fn wire(project: &ProjectSnapshot) -> ProjectWire {
    ProjectWire {
        synced: project.synced.as_ref().map(synced),
        manifest: project.manifest.as_ref().map(manifest),
        job: project.job.as_ref().map(job),
        ready: project.ready,
        server: project.server.as_ref().map(server),
        failure: project.failure.as_ref().map(failure),
    }
}

fn synced(synced: &SyncedView) -> SyncedWire {
    SyncedWire {
        workspace: WorkspaceRef {
            id: synced.workspace_id.clone(),
            name: synced.name.clone(),
        },
        at: synced.at,
        files: synced.files,
        bytes: synced.bytes,
    }
}

fn manifest(manifest: &ManifestView) -> ManifestWire {
    match manifest {
        ManifestView::None => ManifestWire::None,
        ManifestView::Invalid(details) => ManifestWire::Invalid {
            details: details.clone(),
        },
        ManifestView::Ok {
            preview_port,
            start,
        } => ManifestWire::Ok {
            preview_port: *preview_port,
            start: *start,
        },
    }
}

fn job(job: &JobView) -> JobWire {
    JobWire {
        step: match job.step {
            crate::daemon::hub::JobStep::Checking => "checking",
            crate::daemon::hub::JobStep::Copying => "copying",
            crate::daemon::hub::JobStep::Setup => "setup",
            crate::daemon::hub::JobStep::Starting => "starting",
        },
        by: match job.by {
            crate::daemon::hub::JobBy::Person => "person",
            crate::daemon::hub::JobBy::Agent => "agent",
        },
        started_at: job.started_at,
        done: job.done,
        total: job.total,
    }
}

fn server(server: &ServerView) -> ServerWire {
    ServerWire {
        state: if server.running { "running" } else { "exited" },
        url: server.url.clone(),
    }
}

fn failure(failure: &FailureSnapshot) -> FailureWire {
    FailureWire {
        code: failure.code,
        message: failure.message.clone(),
        details: failure.details.clone(),
        output: failure.output,
    }
}

impl fmt::Debug for ProjectWire {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[private]")
    }
}

impl fmt::Debug for SyncedWire {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[private]")
    }
}

impl fmt::Debug for WorkspaceRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[private]")
    }
}

impl fmt::Debug for ManifestWire {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[private]")
    }
}

impl fmt::Debug for JobWire {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[private]")
    }
}

impl fmt::Debug for ServerWire {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[private]")
    }
}

impl fmt::Debug for FailureWire {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[private]")
    }
}
