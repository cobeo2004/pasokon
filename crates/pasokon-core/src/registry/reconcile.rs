//! Matching saved Docker Spaces to live runtimes without changing either.

use super::{Backend, SpaceId, State};
use crate::limits::Power;
use std::collections::{BTreeMap, BTreeSet};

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
/// Names must not have Docker's leading `/`.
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
