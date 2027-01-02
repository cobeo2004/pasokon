//! Starting the dev server and waiting until it is ready or gone.

use std::sync::atomic::Ordering;

use pasokon_core::{CoreError, ReadyUrl};

use super::answer;
use super::errors;
use super::job::Job;
use super::outcome::{self, JobAnswer, ServerCause};
use super::ready;
use super::server;
use super::timing;
use crate::daemon::hub::ServerView;

enum ReadyOutcome {
    Ready,
    NotReady {
        cause: ServerCause,
        state: server::State,
        output: String,
        truncated: bool,
    },
}

impl Job {
    pub(crate) async fn finish_start(
        &self,
        sync: Option<serde_json::Value>,
        commands: Vec<serde_json::Value>,
        start: &str,
        ready_url: Option<&ReadyUrl>,
        url: Option<String>,
        missing: Vec<String>,
    ) -> Result<JobAnswer, super::outcome::JobError> {
        server::stop(&self.connection).await?;
        if let Err(error) = server::start(
            &self.connection,
            self.server_stop.clone(),
            &self.caller_gone,
            start,
        )
        .await
        {
            let _ = server::stop(&self.connection).await;
            self.hub.project_set_server(self.id, None);
            return Err(error.into());
        }
        let mark_ready = sync.is_some();
        match self.wait_ready(ready_url).await {
            Ok(ReadyOutcome::Ready) => {
                self.ready.store(true, Ordering::SeqCst);
                if mark_ready {
                    self.hub.project_setup_succeeded(self.id);
                }
                self.hub.project_set_server(
                    self.id,
                    Some(ServerView {
                        running: true,
                        url: url.clone(),
                    }),
                );
                let state = server::State {
                    running: true,
                    exit_code: None,
                };
                Ok(JobAnswer {
                    value: answer::ok(
                        sync,
                        commands,
                        Some(answer::server_json(state, url)),
                        missing,
                    ),
                    failure: None,
                    output: None,
                })
            }
            Ok(ReadyOutcome::NotReady {
                cause,
                state,
                output,
                truncated,
            }) => {
                self.hub.project_set_server(
                    self.id,
                    Some(ServerView {
                        running: false,
                        url: url.clone(),
                    }),
                );
                let failure = outcome::server_failure(cause);
                let output_view = outcome::output_view(&output, truncated);
                let value = answer::failed(
                    "server",
                    sync,
                    commands,
                    Some(answer::server_json(state, url)),
                    output,
                    truncated,
                    missing,
                );
                Ok(JobAnswer {
                    value,
                    failure: Some(failure),
                    output: Some(output_view),
                })
            }
            Err(error) => {
                let _ = server::stop(&self.connection).await;
                self.hub.project_set_server(self.id, None);
                Err(error.into())
            }
        }
    }

    async fn wait_ready(&self, ready_url: Option<&ReadyUrl>) -> Result<ReadyOutcome, CoreError> {
        let ready = match ready_url {
            Some(url) => {
                ready::wait(&self.connection, url, self.step.clone(), &self.caller_gone).await?
            }
            None => self.wait_stable().await?,
        };
        if ready {
            return Ok(ReadyOutcome::Ready);
        }
        self.not_ready().await
    }

    async fn wait_stable(&self) -> Result<bool, CoreError> {
        let timing = timing::current();
        let deadline = tokio::time::Instant::now() + timing.no_ready_wait;
        loop {
            match server::find_info(&self.connection).await? {
                Some(found) if found.state.running => {}
                _ => return Ok(false),
            }
            let now = tokio::time::Instant::now();
            if now >= deadline {
                return Ok(true);
            }
            let wake = (now + timing.watch_interval).min(deadline);
            tokio::select! {
                biased;
                _ = self.caller_gone.cancelled() => {
                    return Err(errors::caller_gone_error());
                }
                _ = tokio::time::sleep_until(wake) => {}
            }
        }
    }

    async fn not_ready(&self) -> Result<ReadyOutcome, CoreError> {
        let found = server::find_info(&self.connection).await?;
        let Some(found) = found else {
            return Ok(ReadyOutcome::NotReady {
                cause: ServerCause::Exited(None),
                state: server::State {
                    running: false,
                    exit_code: None,
                },
                output: String::new(),
                truncated: false,
            });
        };
        let (output, truncated) = server::output(&self.connection, &found).await;
        if found.state.running {
            let _ = server::stop(&self.connection).await;
            let state = match server::find_info(&self.connection).await? {
                Some(after) => after.state,
                None => server::State {
                    running: false,
                    exit_code: None,
                },
            };
            Ok(ReadyOutcome::NotReady {
                cause: ServerCause::Timeout,
                state,
                output,
                truncated,
            })
        } else {
            Ok(ReadyOutcome::NotReady {
                cause: ServerCause::Exited(found.state.exit_code),
                state: found.state,
                output,
                truncated,
            })
        }
    }
}
