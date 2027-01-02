//! Starting the dev server and waiting until it is ready or gone.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use pasokon_core::{CoreError, ReadyUrl};

use super::answer;
use super::errors;
use super::job::Job;
use super::outcome::{self, JobAnswer, ServerCause};
use super::ready;
use super::server;
use super::timing;
use crate::daemon::desktop::command::stop_process;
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
        self.check_caller()?;
        server::stop(&self.connection).await?;
        self.check_caller()?;
        if let Err(error) = server::start(
            &self.connection,
            self.server_stop.clone(),
            Arc::clone(&self.busy),
            &self.caller_gone,
            start,
        )
        .await
        {
            self.end_server().await;
            self.hub.project_set_server(self.id, None, self.serial);
            return Err(error.into());
        }
        let mark_ready = sync.is_some();
        match self.wait_ready(ready_url).await {
            Ok(ReadyOutcome::Ready) => {
                self.ready.store(true, Ordering::SeqCst);
                if mark_ready {
                    self.hub.project_setup_succeeded(self.id, self.serial);
                }
                self.hub.project_set_server(
                    self.id,
                    Some(ServerView {
                        running: true,
                        url: url.clone(),
                    }),
                    self.serial,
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
                    self.serial,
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
                self.end_server().await;
                self.hub.project_set_server(self.id, None, self.serial);
                Err(error.into())
            }
        }
    }

    /// Ends the server this job started; when the computer cannot be asked, by its tag at once.
    async fn end_server(&self) {
        if server::stop(&self.connection).await.is_err() {
            stop_process(&self.server_stop).await;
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
            let state = server::find(&self.connection).await?;
            self.check_caller()?;
            if state.is_some_and(|state| state.running) {
                return Ok(ReadyOutcome::Ready);
            }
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
        let running_at_found = found.state.running;
        let exit_code = found.state.exit_code;
        let (output, truncated) = server::output(&self.connection, &found).await;
        server::stop(&self.connection).await?;
        let state = if running_at_found {
            match server::find_info(&self.connection).await? {
                Some(after) => after.state,
                None => server::State {
                    running: false,
                    exit_code: None,
                },
            }
        } else {
            found.state
        };
        let cause = if running_at_found {
            ServerCause::Timeout
        } else {
            ServerCause::Exited(exit_code)
        };
        Ok(ReadyOutcome::NotReady {
            cause,
            state,
            output,
            truncated,
        })
    }
}
