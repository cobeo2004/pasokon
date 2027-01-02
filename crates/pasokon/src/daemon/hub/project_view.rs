//! Project snapshot view built from saved and live state.

use std::fmt;

use pasokon_core::{Power, SpaceRecord};

use super::project_types::{JobView, ManifestView, ServerView};
use super::state::Inner;

/// The synced workspace shown in the snapshot, without its path.
#[derive(Clone, PartialEq, Eq)]
pub struct SyncedView {
    /// The workspace id.
    pub workspace_id: String,
    /// The workspace name.
    pub name: String,
    /// When the copy was committed, in milliseconds since 1970.
    pub at: u64,
    /// Files in the copy.
    pub files: u64,
    /// Bytes in the copy.
    pub bytes: u64,
}

impl fmt::Debug for SyncedView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SyncedView")
            .field("workspace_id", &self.workspace_id)
            .field("name", &"[private]")
            .field("at", &self.at)
            .field("files", &self.files)
            .field("bytes", &self.bytes)
            .finish()
    }
}

/// A failure as shown in the snapshot.
#[derive(Clone, PartialEq, Eq)]
pub struct FailureSnapshot {
    /// The failure code text.
    pub code: &'static str,
    /// One plain sentence.
    pub message: String,
    /// Plain details.
    pub details: Vec<String>,
    /// Whether the output route has lines.
    pub output: bool,
}

impl fmt::Debug for FailureSnapshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FailureSnapshot")
            .field("code", &self.code)
            .field("message", &self.message)
            .field("details", &"[private]")
            .field("output", &self.output)
            .finish()
    }
}

/// The project part of one Space in a snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectSnapshot {
    /// What `/workspace` holds.
    pub synced: Option<SyncedView>,
    /// The manifest view, or null while no workspace is known.
    pub manifest: Option<ManifestView>,
    /// The running job, if any.
    pub job: Option<JobView>,
    /// Whether setup ran through for what is synced.
    pub ready: bool,
    /// The dev server as last known.
    pub server: Option<ServerView>,
    /// The last failed run.
    pub failure: Option<FailureSnapshot>,
}

/// Builds the project part of one Space's snapshot under the hub lock.
pub(crate) fn snapshot(
    inner: &Inner,
    id: pasokon_core::SpaceId,
    record: &SpaceRecord,
) -> ProjectSnapshot {
    let live = inner.projects.get(&id);
    let synced = record.synced.as_ref().map(|synced| SyncedView {
        workspace_id: synced.workspace.workspace_id.clone(),
        name: synced.workspace.name.clone(),
        at: synced.at,
        files: synced.files,
        bytes: synced.bytes,
    });
    let ready = record.synced.as_ref().is_some_and(|synced| synced.ready);
    let server_visible = inner
        .runtime
        .get(&id)
        .is_some_and(|runtime| matches!(runtime.runtime.power, Power::Running | Power::Paused));
    ProjectSnapshot {
        synced,
        manifest: live.and_then(|live| live.manifest.clone()),
        job: live.and_then(|live| live.job.clone()),
        ready,
        server: if server_visible {
            live.and_then(|live| live.server.clone())
        } else {
            None
        },
        failure: live.and_then(|live| {
            live.failure.as_ref().map(|failure| FailureSnapshot {
                code: failure.code,
                message: failure.message.clone(),
                details: failure.details.clone(),
                output: live
                    .output
                    .as_ref()
                    .is_some_and(|output| !output.lines.is_empty()),
            })
        }),
    }
}
