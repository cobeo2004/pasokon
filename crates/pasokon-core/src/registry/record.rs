//! Saved Space records, backends, guests and workspace bindings.

use super::SpaceId;
use crate::lease::Lease;
use crate::shared::Private;
use serde::{Deserialize, Serialize};

/// The backend that runs a Space.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Backend {
    /// A local Docker container.
    Docker,
    /// A remote desktop reached by URL.
    Remote,
    /// A local Lume virtual machine.
    Lume,
}

/// The guest operating system inside a Space.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Guest {
    /// A Linux desktop.
    Linux,
    /// A macOS desktop.
    Macos,
    /// A Windows desktop.
    Windows,
}

/// An Orca workspace bound to a Space.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Binding {
    /// The Orca workspace id.
    pub workspace_id: String,
    /// The workspace name.
    pub name: String,
    /// The absolute workspace path.
    pub path: String,
}

/// What is synced into a Space's `/workspace`, saved with its Space.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Synced {
    /// The workspace whose project is in `/workspace`.
    pub workspace: Binding,
    /// When the copy was committed, in milliseconds since 1970.
    pub at: u64,
    /// How many regular files the copy holds.
    pub files: u64,
    /// How many bytes the copy holds.
    pub bytes: u64,
    /// Whether the setup ran through for this copy.
    pub ready: bool,
}

impl std::fmt::Debug for Synced {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Synced")
            .field("workspace", &"[private]")
            .field("at", &self.at)
            .field("files", &self.files)
            .field("bytes", &self.bytes)
            .field("ready", &self.ready)
            .finish()
    }
}

/// One saved Space and its lease.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpaceRecord {
    /// The Space id.
    pub id: SpaceId,
    /// The Space display name.
    pub name: String,
    /// The backend that runs the Space.
    pub backend: Backend,
    /// The guest operating system.
    pub guest: Guest,
    /// Whether a person paused the Space.
    pub paused_by_person: bool,
    /// The workspace currently bound to the Space, if any.
    #[serde(deserialize_with = "Option::deserialize")]
    pub binding: Option<Binding>,
    /// The last bound workspace name after its workspace was removed.
    #[serde(deserialize_with = "Option::deserialize")]
    pub removed_workspace: Option<String>,
    /// The Space control lease.
    pub lease: Lease,
    /// When the Space was created, in milliseconds since 1970.
    pub created_at: u64,
    /// When the Space last had activity, in milliseconds since 1970.
    pub last_active_at: u64,
    /// The remote computer's normalized address, for remote Spaces only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_address: Option<Private>,
    /// What was last synced into this Space, if anything.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub synced: Option<Synced>,
}
