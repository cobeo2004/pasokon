//! One file: its plan, retries, finish and progress updates.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tokio::sync::mpsc::UnboundedSender;
use tokio_util::sync::CancellationToken;

use super::attempt;
use super::error::{AttemptError, FetchError};
use super::files;
use super::manifest::{Layer, bare_hex};
use super::pins::{self, Source};
use super::registry::Registry;

/// Where a finished part goes.
#[derive(Debug, Clone)]
pub(crate) enum Destination {
    Layer { target: PathBuf },
    Package,
}

/// One file to download into a part and maybe rename.
#[derive(Debug, Clone)]
pub(crate) struct FilePlan {
    pub id: Option<usize>,
    pub url: String,
    pub hex: String,
    pub size: u64,
    pub part: PathBuf,
    pub destination: Destination,
    pub auth: bool,
}

/// Progress changes sent from a file task to the coordinator.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Update {
    Set { id: usize, value: u64 },
    Received,
}

#[derive(Clone)]
pub(crate) struct FileContext {
    pub registry: Arc<Registry>,
    pub source: Arc<Source>,
    pub cancel: CancellationToken,
    pub updates: Option<UnboundedSender<Update>>,
}

pub(crate) enum Outcome {
    Done,
    Retry { new_bytes: bool },
    WrongHash { new_bytes: bool },
}

pub(crate) fn layer_url(source: &Source, hex: &str) -> String {
    format!(
        "{}/v2/{}/blobs/sha256:{}",
        source.registry.trim_end_matches('/'),
        source.repository,
        hex
    )
}

/// Downloads one layer into the layer cache; used by the live test.
pub async fn fetch_layer(
    home: &Path,
    source: &Source,
    manifest_hex: &str,
    layer: &Layer,
    cancel: CancellationToken,
) -> Result<(), FetchError> {
    let manifest_hex = bare_hex(manifest_hex)?.to_owned();
    let hex = bare_hex(&layer.digest)?.to_owned();
    files::ensure_dir_under(home, Path::new("lume-download"))?;
    files::ensure_dir_under(
        home,
        &pins::layer_dir_rel(&manifest_hex, &source.repository),
    )?;
    let registry = Arc::new(Registry::new(source)?);
    let ctx = FileContext {
        registry,
        source: Arc::new(source.clone()),
        cancel: cancel.clone(),
        updates: None,
    };
    let plan = FilePlan {
        id: None,
        url: layer_url(source, &hex),
        hex: hex.clone(),
        size: layer.size,
        part: pins::part_path(home, &hex),
        destination: Destination::Layer {
            target: pins::layer_path(home, &manifest_hex, &source.repository, &hex),
        },
        auth: true,
    };
    fetch_file(&ctx, &plan).await
}

pub(crate) async fn fetch_file(ctx: &FileContext, plan: &FilePlan) -> Result<(), FetchError> {
    let mut wait_index = 0usize;
    let mut wrong_hashes = 0u32;
    loop {
        if ctx.cancel.is_cancelled() {
            return Err(FetchError::Cancelled);
        }
        let outcome = attempt::try_file(ctx, plan).await;
        let had_bytes = match outcome {
            Ok(Outcome::Done) => return Ok(()),
            Ok(Outcome::Retry { new_bytes }) => new_bytes,
            Ok(Outcome::WrongHash { new_bytes }) => {
                wrong_hashes = wrong_hashes.saturating_add(1);
                if wrong_hashes >= 3 {
                    return Err(FetchError::Corrupt);
                }
                new_bytes
            }
            Err(AttemptError::Fatal(error)) => return Err(error),
            Err(AttemptError::Retry) => false,
        };
        if had_bytes {
            wait_index = 0;
        }
        let wait = pins::retry_wait(&ctx.source.limits.retries, wait_index);
        wait_index = pins::next_wait_index(&ctx.source.limits.retries, wait_index);
        tokio::select! {
            _ = ctx.cancel.cancelled() => return Err(FetchError::Cancelled),
            _ = tokio::time::sleep(wait) => {}
        }
    }
}

pub(crate) async fn discard(ctx: &FileContext, plan: &FilePlan) -> Result<(), AttemptError> {
    let _ = files::remove_regular(&plan.part)
        .await
        .map_err(AttemptError::Fatal)?;
    set_progress(ctx, plan, 0);
    Ok(())
}

pub(crate) async fn finish(plan: &FilePlan) -> Result<(), AttemptError> {
    files::sync_regular(&plan.part)
        .await
        .map_err(AttemptError::Fatal)?;
    if let Destination::Layer { target } = &plan.destination {
        files::rename_replace(&plan.part, target).map_err(AttemptError::Fatal)?;
    }
    Ok(())
}

pub(crate) fn set_progress(ctx: &FileContext, plan: &FilePlan, value: u64) {
    if let (Some(tx), Some(id)) = (&ctx.updates, plan.id) {
        let _ = tx.send(Update::Set { id, value });
    }
}

pub(crate) fn received(ctx: &FileContext) {
    if let Some(tx) = &ctx.updates {
        let _ = tx.send(Update::Received);
    }
}
