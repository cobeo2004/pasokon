//! Live project state updates: server, manifest, output, dismiss and cancel.

use pasokon_core::SpaceId;

use super::project_types::{FailureView, JobBy, ManifestView, OutputView, ProjectLive, ServerView};
use super::state::Hub;

impl Hub {
    /// Clears the known server state for a stopped or restarted computer.
    pub(crate) fn project_clear_server(&self, id: SpaceId) {
        let changed = {
            let inner = self.lock();
            inner
                .projects
                .get(&id)
                .is_some_and(|live| live.server.is_some())
        };
        if !changed {
            return;
        }
        {
            let mut inner = self.lock();
            if let Some(live) = inner.projects.get_mut(&id) {
                live.server = None;
            }
        }
        self.bump();
    }

    /// Sets the known server state, bumping only when it changed.
    pub(crate) fn project_set_server(&self, id: SpaceId, server: Option<ServerView>) {
        let changed = {
            let mut inner = self.lock();
            match inner.projects.get_mut(&id) {
                Some(live) => {
                    if live.server != server {
                        live.server = server;
                        true
                    } else {
                        false
                    }
                }
                None => {
                    if server.is_some() {
                        inner.projects.insert(
                            id,
                            ProjectLive {
                                server,
                                ..Default::default()
                            },
                        );
                        true
                    } else {
                        false
                    }
                }
            }
        };
        if changed {
            self.bump();
        }
    }

    /// Updates the manifest view and its ready address, bumping only when either changed.
    pub(crate) fn project_update_manifest(
        &self,
        id: SpaceId,
        manifest: Option<ManifestView>,
        ready_url: Option<String>,
    ) {
        let changed = {
            let mut inner = self.lock();
            let live = inner.projects.entry(id).or_default();
            if live.manifest == manifest && live.ready_url == ready_url {
                false
            } else {
                live.manifest = manifest;
                live.ready_url = ready_url.clone();
                if let Some(server) = live.server.as_mut()
                    && server.url != ready_url
                {
                    server.url = ready_url;
                }
                true
            }
        };
        if changed {
            self.bump();
        }
    }

    /// Returns the manifest view and ready address currently held for a computer.
    pub(crate) fn project_manifest_live(
        &self,
        id: SpaceId,
    ) -> (Option<ManifestView>, Option<String>) {
        let inner = self.lock();
        match inner.projects.get(&id) {
            Some(live) => (live.manifest.clone(), live.ready_url.clone()),
            None => (None, None),
        }
    }

    /// Records a failure for a job that was cancelled while running.
    pub(crate) fn project_failure_only(
        &self,
        id: SpaceId,
        failure: FailureView,
        output: Option<OutputView>,
    ) {
        let changed = {
            let mut inner = self.lock();
            let live = inner.projects.entry(id).or_default();
            if live.failure.as_ref() == Some(&failure) && live.output == output {
                false
            } else {
                live.failure = Some(failure);
                live.output = output;
                true
            }
        };
        if changed {
            self.bump();
        }
    }

    /// Returns the lines and truncation flag of the last failed setup or server run.
    pub(crate) fn project_output(&self, id: SpaceId) -> OutputView {
        let inner = self.lock();
        inner
            .projects
            .get(&id)
            .and_then(|live| live.output.clone())
            .unwrap_or(OutputView {
                lines: Vec::new(),
                truncated: false,
            })
    }

    /// Clears failure and output for a computer; answers whether anything changed.
    pub(crate) fn project_dismiss(&self, id: SpaceId) -> bool {
        let changed = {
            let mut inner = self.lock();
            match inner.projects.get_mut(&id) {
                Some(live) => live.failure.take().is_some() | live.output.take().is_some(),
                None => false,
            }
        };
        if changed {
            self.bump();
        }
        changed
    }

    /// Cancels the running project job, whoever started it; answers whether one was running.
    pub(crate) fn project_cancel(&self, id: SpaceId) -> bool {
        let token = {
            let mut inner = self.lock();
            match inner.projects.get_mut(&id) {
                Some(live) if live.job.is_some() => {
                    live.cancelled_by = Some(JobBy::Person);
                    live.cancel.clone()
                }
                _ => None,
            }
        };
        match token {
            Some(token) => {
                token.cancel();
                true
            }
            None => false,
        }
    }
}
