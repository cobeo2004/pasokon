//! Resolving the host folder of the workspace a project job runs on.

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

use pasokon_core::{Binding, CoreError, SpaceId};

use super::errors;
use super::listing;
use crate::daemon::Hub;
use crate::daemon::desktop::files::host_path;

/// One resolved workspace for a project job.
pub(crate) struct Resolved {
    pub(crate) binding: Binding,
    pub(crate) root: PathBuf,
    pub(crate) source: String,
}

impl fmt::Debug for Resolved {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Resolved")
            .field("binding", &"[private]")
            .field("root", &"[private]")
            .field("source", &self.source)
            .finish()
    }
}

/// Resolves the computer's own workspace, or the one a person synced there.
pub(crate) async fn resolve_agent(hub: &Arc<Hub>, id: SpaceId) -> Result<Resolved, CoreError> {
    let (binding, synced) = hub.project_space_state(id)?;
    let binding = match binding.or_else(|| synced.map(|synced| synced.workspace)) {
        Some(binding) => binding,
        None => return Err(errors::no_workspace()),
    };
    from_binding(binding).await
}

/// Resolves a known workspace binding into its canonical host folder and source id.
pub(crate) async fn from_binding(binding: Binding) -> Result<Resolved, CoreError> {
    let stored = binding.path.clone();
    let root = tokio::task::spawn_blocking(move || host_path::workspace_root(Some(stored)))
        .await
        .map_err(|_| errors::desktop_failed())??;
    let source = listing::sha256_hex(binding.workspace_id.as_bytes());
    Ok(Resolved {
        binding,
        root,
        source,
    })
}
