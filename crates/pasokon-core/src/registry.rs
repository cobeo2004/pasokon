//! Space ids, saved records, workspace bindings and container reconciliation.

use crate::error::{CoreError, ErrorCode};
use crate::lease::Lease;
use crate::limits::Power;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Component, Path};

/// The current version of the saved state format.
pub const STATE_VERSION: u32 = 1;

/// A Space identifier made of 16 lowercase hex characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SpaceId([u8; 8]);

impl SpaceId {
    /// Builds an id from eight bytes, formatted as lowercase hex.
    pub fn from_bytes(bytes: [u8; 8]) -> Self {
        Self(bytes)
    }

    /// Parses exactly 16 lowercase hex characters into an id.
    pub fn parse(text: &str) -> Result<Self, CoreError> {
        if text.len() != 16 {
            return Err(invalid_id());
        }
        let mut value = 0u64;
        for byte in text.bytes() {
            let digit = match byte {
                b'0'..=b'9' => byte - b'0',
                b'a'..=b'f' => byte - b'a' + 10,
                _ => return Err(invalid_id()),
            };
            value = (value << 4) | u64::from(digit);
        }
        Ok(Self(value.to_be_bytes()))
    }

    /// Returns the Docker container name for this Space.
    pub fn container_name(&self) -> String {
        format!("pasokon-{self}")
    }

    /// Parses a Docker container name, accepting only the exact pasokon shape.
    pub fn from_container_name(name: &str) -> Option<Self> {
        let text = name.strip_prefix("pasokon-")?;
        Self::parse(text).ok()
    }
}

fn invalid_id() -> CoreError {
    CoreError::new(
        ErrorCode::InvalidInput,
        "Space id must be 16 lowercase hex characters.",
    )
}

impl fmt::Display for SpaceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for byte in self.0 {
            write!(f, "{byte:02x}")?;
        }
        Ok(())
    }
}

impl Serialize for SpaceId {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for SpaceId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).map_err(<D::Error as serde::de::Error>::custom)
    }
}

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
    /// The workspace currently bound to the Space, if any.
    pub binding: Option<Binding>,
    /// The last bound workspace name after its workspace was removed.
    pub removed_workspace: Option<String>,
    /// The Space control lease.
    pub lease: Lease,
    /// When the Space was created, in milliseconds since 1970.
    pub created_at: u64,
    /// When the Space last had activity, in milliseconds since 1970.
    pub last_active_at: u64,
}

/// All saved pasokon Spaces.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    /// The saved state format version.
    pub version: u32,
    /// Saved Spaces keyed by id.
    pub spaces: BTreeMap<SpaceId, SpaceRecord>,
}

impl Default for State {
    fn default() -> Self {
        Self::new()
    }
}

impl State {
    /// Creates an empty state at the current version.
    pub fn new() -> Self {
        Self {
            version: STATE_VERSION,
            spaces: BTreeMap::new(),
        }
    }

    /// Loads state from JSON, rejecting bad JSON, versions or mismatched keys.
    pub fn load(json: &str) -> Result<Self, CoreError> {
        let state: Self = serde_json::from_str(json).map_err(|_| state_unreadable())?;
        if state.version != STATE_VERSION {
            return Err(state_unreadable());
        }
        for (key, record) in &state.spaces {
            if key != &record.id {
                return Err(state_unreadable());
            }
        }
        Ok(state)
    }

    /// Serializes the state to JSON.
    pub fn to_json(&self) -> Result<String, CoreError> {
        serde_json::to_string(self).map_err(|_| {
            CoreError::new(
                ErrorCode::BackendFailed,
                "The state file could not be written.",
            )
        })
    }

    /// Adds a Space after validating its name, id and workspace binding.
    pub fn add(&mut self, mut record: SpaceRecord) -> Result<(), CoreError> {
        let name = record.name.trim().to_string();
        let length = name.chars().count();
        if length == 0 || length > 80 {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                "Space name must be between 1 and 80 characters.",
            ));
        }
        if self.spaces.contains_key(&record.id) {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                "A space with this id already exists.",
            ));
        }
        if let Some(binding) = &record.binding {
            let bound = self.spaces.values().any(|space| {
                space
                    .binding
                    .as_ref()
                    .is_some_and(|other| other.workspace_id == binding.workspace_id)
            });
            if bound {
                return Err(CoreError::new(
                    ErrorCode::InvalidInput,
                    "A space already exists for this workspace.",
                ));
            }
        }
        record.name = name;
        self.spaces.insert(record.id, record);
        Ok(())
    }

    /// Clears the removed-workspace marker from a Space.
    pub fn keep(&mut self, id: SpaceId) -> Result<(), CoreError> {
        let record = self.spaces.get_mut(&id).ok_or_else(space_not_found)?;
        record.removed_workspace = None;
        Ok(())
    }

    /// Removes and returns a Space.
    pub fn remove(&mut self, id: SpaceId) -> Result<SpaceRecord, CoreError> {
        self.spaces.remove(&id).ok_or_else(space_not_found)
    }

    /// Marks a Space standalone after its bound workspace is removed.
    pub fn workspace_removed(&mut self, workspace_id: &str) -> Option<SpaceId> {
        for (id, record) in &mut self.spaces {
            let matches = record
                .binding
                .as_ref()
                .is_some_and(|binding| binding.workspace_id == workspace_id);
            if matches {
                let id = *id;
                if let Some(binding) = record.binding.take() {
                    record.removed_workspace = Some(binding.name);
                }
                return Some(id);
            }
        }
        None
    }

    /// Refreshes bound workspace names and paths and optionally removes missing bonds.
    pub fn sync_workspaces(&mut self, list: &[Binding], complete: bool) -> Vec<SpaceId> {
        let mut removed = Vec::new();
        for (id, record) in &mut self.spaces {
            let workspace_id = match &record.binding {
                Some(binding) => binding.workspace_id.clone(),
                None => continue,
            };
            if let Some(found) = list
                .iter()
                .find(|binding| binding.workspace_id == workspace_id)
            {
                if let Some(binding) = record.binding.as_mut() {
                    binding.name = found.name.clone();
                    binding.path = found.path.clone();
                }
            } else if complete {
                if let Some(binding) = record.binding.take() {
                    record.removed_workspace = Some(binding.name);
                }
                removed.push(*id);
            }
        }
        removed
    }

    /// Resolves which Space an explicit id, environment id or folder refers to.
    pub fn resolve(
        &self,
        explicit: Option<&str>,
        env: Option<&str>,
        cwd: Option<&str>,
    ) -> Result<SpaceId, CoreError> {
        if let Some(value) = explicit {
            return self.resolve_id(value);
        }
        if let Some(value) = env.filter(|value| !value.is_empty()) {
            return self.resolve_id(value);
        }
        let cwd = cwd.ok_or_else(space_not_found)?;
        let cwd_parts = path_parts(cwd).ok_or_else(space_not_found)?;
        let mut best: Option<(SpaceId, usize)> = None;
        for (id, record) in &self.spaces {
            let Some(binding) = &record.binding else {
                continue;
            };
            let Some(bound_parts) = path_parts(&binding.path) else {
                continue;
            };
            if !cwd_parts.starts_with(&bound_parts) {
                continue;
            }
            let length = bound_parts.len();
            match best {
                Some((_, best_length)) if best_length >= length => {}
                _ => best = Some((*id, length)),
            }
        }
        best.map(|(id, _)| id).ok_or_else(space_not_found)
    }

    fn resolve_id(&self, value: &str) -> Result<SpaceId, CoreError> {
        let id = SpaceId::parse(value).map_err(|_| space_not_found())?;
        if self.spaces.contains_key(&id) {
            Ok(id)
        } else {
            Err(space_not_found())
        }
    }
}

fn space_not_found() -> CoreError {
    CoreError::new(ErrorCode::SpaceNotFound, "Space not found.")
}

fn state_unreadable() -> CoreError {
    CoreError::new(
        ErrorCode::BackendFailed,
        "The state file could not be read.",
    )
}

#[derive(PartialEq, Eq)]
enum PathPart {
    Root,
    Prefix(String),
    Name(String),
}

fn path_parts(text: &str) -> Option<Vec<PathPart>> {
    let path = Path::new(text);
    if !path.is_absolute() {
        return None;
    }
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            Component::RootDir => parts.push(PathPart::Root),
            Component::Prefix(prefix) => {
                parts.push(PathPart::Prefix(prefix.as_os_str().to_str()?.to_string()));
            }
            Component::CurDir => {}
            Component::Normal(name) => parts.push(PathPart::Name(name.to_str()?.to_string())),
            Component::ParentDir => return None,
        }
    }
    Some(parts)
}

/// A container or runtime instance reported by a backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Runtime {
    /// The backend runtime id.
    pub runtime_id: String,
    /// The runtime name, such as a Docker container name.
    pub name: String,
    /// The current power state.
    pub power: Power,
    /// When the runtime was created, in milliseconds since 1970.
    pub created_at: Option<u64>,
}

/// The result of matching saved Spaces against live runtimes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reconciled {
    /// Docker Spaces matched to exactly one runtime.
    pub attached: BTreeMap<SpaceId, Runtime>,
    /// Docker Spaces with no or ambiguous runtime.
    pub missing: Vec<SpaceId>,
    /// Runtimes that did not attach to a Docker Space.
    pub orphans: Vec<Runtime>,
}

/// Matches saved Docker Spaces to live runtimes without changing either.
pub fn reconcile(state: &State, runtimes: &[Runtime]) -> Reconciled {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for runtime in runtimes {
        *counts.entry(runtime.name.as_str()).or_insert(0) += 1;
    }
    let mut attached = BTreeMap::new();
    let mut missing = Vec::new();
    let mut attached_names = BTreeSet::new();
    for (id, record) in &state.spaces {
        if record.backend != Backend::Docker {
            continue;
        }
        let name = id.container_name();
        let count = counts.get(name.as_str()).map_or(0, |count| *count);
        if count == 1 {
            if let Some(runtime) = runtimes.iter().find(|runtime| runtime.name == name) {
                attached.insert(*id, runtime.clone());
                attached_names.insert(name);
            } else {
                missing.push(*id);
            }
        } else {
            missing.push(*id);
        }
    }
    let orphans = runtimes
        .iter()
        .filter(|runtime| !attached_names.contains(&runtime.name))
        .cloned()
        .collect();
    Reconciled {
        attached,
        missing,
        orphans,
    }
}
