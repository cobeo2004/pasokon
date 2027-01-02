//! The download coordinator: four file tasks at once, progress, stall and cancel.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use tokio::sync::mpsc::UnboundedReceiver;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use super::blob::{self, Destination, FileContext, FilePlan, Update};
use super::error::FetchError;
use super::gateway;
use super::job::Progress;
use super::pins;

pub(crate) struct Watcher<'a, F> {
    pub(crate) pending: VecDeque<FilePlan>,
    pub(crate) ctx: FileContext,
    pub(crate) rx: UnboundedReceiver<Update>,
    pub(crate) home: PathBuf,
    pub(crate) values: Vec<u64>,
    pub(crate) total: u64,
    pub(crate) initial_done: u64,
    pub(crate) local: CancellationToken,
    pub(crate) external: CancellationToken,
    pub(crate) stall: Duration,
    pub(crate) progress: &'a F,
}

impl<F: Fn(Progress) + Send + Sync> Watcher<'_, F> {
    pub(crate) async fn run(self) -> Result<Vec<u64>, FetchError> {
        let Watcher {
            mut pending,
            ctx,
            mut rx,
            home,
            mut values,
            total,
            initial_done,
            local,
            external,
            stall,
            progress,
        } = self;
        let mut tasks: JoinSet<Result<(), FetchError>> = JoinSet::new();
        refill(&mut tasks, &mut pending, &ctx, &home);
        let mut last_byte = Instant::now();
        let mut last_emit = Instant::now();
        let mut last_value = initial_done;
        loop {
            while let Ok(update) = rx.try_recv() {
                apply_update(update, &mut values, &mut last_byte);
            }
            let current = current_done(&values, total);
            if current != last_value && last_emit.elapsed() >= pins::PROGRESS_INTERVAL {
                progress(Progress {
                    done: current,
                    total,
                });
                last_value = current;
                last_emit = Instant::now();
            }
            if pending.is_empty() && tasks.is_empty() {
                while let Ok(update) = rx.try_recv() {
                    apply_update(update, &mut values, &mut last_byte);
                }
                break;
            }
            let current = current_done(&values, total);
            let next_progress = if current != last_value {
                last_emit + pins::PROGRESS_INTERVAL
            } else {
                last_emit + Duration::from_secs(3600)
            };
            let stall_at = last_byte + stall;
            tokio::select! {
                _ = external.cancelled() => {
                    let done = stop(
                        &mut tasks,
                        &local,
                        &mut rx,
                        &mut values,
                        &mut last_byte,
                        total,
                    )
                    .await;
                    progress(Progress { done, total });
                    return Err(FetchError::Cancelled);
                }
                maybe = rx.recv() => {
                    if let Some(update) = maybe {
                        apply_update(update, &mut values, &mut last_byte);
                    }
                }
                joined = tasks.join_next(), if !tasks.is_empty() => {
                    match joined {
                        Some(Ok(Ok(()))) => {
                            refill(&mut tasks, &mut pending, &ctx, &home);
                        }
                        Some(Ok(Err(error))) => {
                            let done = stop(
                                &mut tasks,
                                &local,
                                &mut rx,
                                &mut values,
                                &mut last_byte,
                                total,
                            )
                            .await;
                            progress(Progress { done, total });
                            return Err(error);
                        }
                        Some(Err(_)) => {
                            let done = stop(
                                &mut tasks,
                                &local,
                                &mut rx,
                                &mut values,
                                &mut last_byte,
                                total,
                            )
                            .await;
                            progress(Progress { done, total });
                            return Err(FetchError::Io);
                        }
                        None => {}
                    }
                }
                _ = tokio::time::sleep_until(tokio::time::Instant::from_std(next_progress)) => {}
                _ = tokio::time::sleep_until(tokio::time::Instant::from_std(stall_at)) => {
                    if last_byte.elapsed() >= stall {
                        let done = stop(
                            &mut tasks,
                            &local,
                            &mut rx,
                            &mut values,
                            &mut last_byte,
                            total,
                        )
                        .await;
                        progress(Progress { done, total });
                        return Err(FetchError::Unreachable);
                    }
                }
            }
        }
        Ok(values)
    }
}

async fn stop(
    tasks: &mut JoinSet<Result<(), FetchError>>,
    local: &CancellationToken,
    rx: &mut UnboundedReceiver<Update>,
    values: &mut [u64],
    last_byte: &mut Instant,
    total: u64,
) -> u64 {
    local.cancel();
    tasks.abort_all();
    while tasks.join_next().await.is_some() {}
    while let Ok(update) = rx.try_recv() {
        apply_update(update, values, last_byte);
    }
    current_done(values, total)
}

pub(crate) fn current_done(values: &[u64], total: u64) -> u64 {
    let mut sum = 0u64;
    for value in values {
        sum = sum.saturating_add(*value);
    }
    if sum > total { total } else { sum }
}

fn apply_update(update: Update, values: &mut [u64], last_byte: &mut Instant) {
    match update {
        Update::Received => *last_byte = Instant::now(),
        Update::Set { id, value } => {
            if let Some(slot) = values.get_mut(id) {
                *slot = value;
            }
        }
    }
}

fn refill(
    tasks: &mut JoinSet<Result<(), FetchError>>,
    pending: &mut VecDeque<FilePlan>,
    ctx: &FileContext,
    home: &Path,
) {
    while tasks.len() < pins::CONCURRENT_FILES {
        let Some(plan) = pending.pop_front() else {
            break;
        };
        let task_ctx = ctx.clone();
        let home = home.to_path_buf();
        tasks.spawn(run_plan(plan, task_ctx, home));
    }
}

async fn run_plan(plan: FilePlan, ctx: FileContext, home: PathBuf) -> Result<(), FetchError> {
    let package = matches!(&plan.destination, Destination::Package);
    blob::fetch_file(&ctx, &plan).await?;
    if package {
        gateway::extract(&home, ctx.source.as_ref(), &plan.part, &ctx.cancel).await?;
    }
    Ok(())
}
