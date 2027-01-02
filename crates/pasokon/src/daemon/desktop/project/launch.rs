//! Starting the dev server and waiting until it is ready or gone.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use pasokon_core::{CoreError, ReadyUrl};

use super::answer;
use super::errors;
use super::job::Job;
use super::ready;
use super::server;
use super::timing;
use crate::daemon::desktop::command::stop_process;

enum ReadyOutcome {
    Ready,
    NotReady {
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
    ) -> Result<serde_json::Value, CoreError> {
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
            return Err(error);
        }
        match self.wait_ready(ready_url).await {
            Ok(ReadyOutcome::Ready) => {
                self.ready.store(true, Ordering::SeqCst);
                let state = server::State {
                    running: true,
                    exit_code: None,
                };
                Ok(answer::ok(
                    sync,
                    commands,
                    Some(answer::server_json(state, url)),
                    missing,
                ))
            }
            Ok(ReadyOutcome::NotReady {
                state,
                output,
                truncated,
            }) => Ok(answer::failed(
                "server",
                sync,
                commands,
                Some(answer::server_json(state, url)),
                output,
                truncated,
                missing,
            )),
            Err(error) => {
                self.end_server().await;
                Err(error)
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
                state: server::State {
                    running: false,
                    exit_code: None,
                },
                output: String::new(),
                truncated: false,
            });
        };
        let (output, truncated) = server::output(&self.connection, &found).await;
        server::stop(&self.connection).await?;
        let state = if found.state.running {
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
        Ok(ReadyOutcome::NotReady {
            state,
            output,
            truncated,
        })
    }
}
