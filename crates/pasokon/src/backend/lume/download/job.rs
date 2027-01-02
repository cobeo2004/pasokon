//! Everything together: fetch the image and gateway, or check their sizes.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::blob::{self, Destination, FileContext, FilePlan, Update};
use super::error::FetchError;
use super::files::{self, Entry};
use super::gateway;
use super::manifest::{self, bare_hex, digest_hex};
use super::pins::{self, Source};
use super::registry::Registry;
use super::room;
use super::watch::{self, Watcher};

/// Bytes done and total over the different layers and the package.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
}

struct CancelGuard(CancellationToken);

impl Drop for CancelGuard {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

/// Fetches the pinned image layers and gateway package into `home`.
pub async fn fetch(
    home: &Path,
    source: &Source,
    cancel: CancellationToken,
    progress: impl Fn(Progress) + Send + Sync,
) -> Result<(), FetchError> {
    if cancel.is_cancelled() {
        return Err(FetchError::Cancelled);
    }
    let manifest_hex = digest_hex(&source.manifest_digest)?.to_owned();
    let package_hex = bare_hex(&source.package_sha256)?.to_owned();
    files::ensure_dir_under(home, Path::new("lume-download"))?;
    let registry = Arc::new(Registry::new(source)?);
    let manifest = tokio::select! {
        _ = cancel.cancelled() => return Err(FetchError::Cancelled),
        result = manifest::get_with(home, source, &registry, cancel.clone()) => result?,
    };
    if cancel.is_cancelled() {
        return Err(FetchError::Cancelled);
    }
    files::ensure_dir_under(
        home,
        &pins::layer_dir_rel(&manifest_hex, &source.repository),
    )?;
    files::ensure_dir_under(home, Path::new("bin"))?;
    let gateway_done = gateway::existing_good(home, source, &cancel).await?;
    if cancel.is_cancelled() {
        return Err(FetchError::Cancelled);
    }
    let mut unique = manifest.unique_layers();
    unique.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.digest.cmp(&b.digest)));
    let package_id = unique.len();
    let mut values = vec![0u64; package_id + 1];
    let mut plans: Vec<FilePlan> = Vec::new();
    let mut missing: u64 = 0;
    let mut total = source.package_size;
    for layer in &unique {
        total = total.checked_add(layer.size).ok_or(FetchError::Corrupt)?;
    }
    for (index, layer) in unique.iter().enumerate() {
        let target = pins::layer_path(home, &manifest_hex, &source.repository, &layer.digest);
        let part = pins::part_path(home, &layer.digest);
        match files::inspect(&target)? {
            Entry::File(len) if len == layer.size => {
                values[index] = layer.size;
                continue;
            }
            Entry::File(_) | Entry::Missing => {}
            Entry::Dir => return Err(FetchError::Blocked),
        }
        let have = scan_part(&part, layer.size).await?;
        values[index] = have;
        missing = missing.saturating_add(layer.size.saturating_sub(have));
        plans.push(FilePlan {
            id: Some(index),
            url: blob::layer_url(source, &layer.digest),
            hex: layer.digest.clone(),
            size: layer.size,
            part,
            destination: Destination::Layer { target },
            auth: true,
        });
    }
    if gateway_done {
        values[package_id] = source.package_size;
    } else {
        let part = pins::part_path(home, &package_hex);
        let have = scan_part(&part, source.package_size).await?;
        values[package_id] = have;
        missing = missing.saturating_add(source.package_size.saturating_sub(have));
        plans.push(FilePlan {
            id: Some(package_id),
            url: source.package_url.clone(),
            hex: package_hex.clone(),
            size: source.package_size,
            part,
            destination: Destination::Package,
            auth: false,
        });
    }
    plans.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.hex.cmp(&b.hex)));
    let initial_done = watch::current_done(&values, total);
    progress(Progress {
        done: initial_done,
        total,
    });
    if let Err(error) = room::check(source, home, missing) {
        progress(Progress {
            done: initial_done,
            total,
        });
        return Err(error);
    }
    if plans.is_empty() {
        if let Err(error) = cleanup_parts(home, &unique, &package_hex).await {
            progress(Progress {
                done: initial_done,
                total,
            });
            return Err(error);
        }
        progress(Progress {
            done: initial_done,
            total,
        });
        return Ok(());
    }
    let local = CancellationToken::new();
    let _guard = CancelGuard(local.clone());
    let (tx, rx) = mpsc::unbounded_channel::<Update>();
    let ctx = FileContext {
        registry,
        source: Arc::new(source.clone()),
        cancel: local.clone(),
        updates: Some(tx),
    };
    let watcher = Watcher {
        pending: plans.into_iter().collect(),
        ctx,
        rx,
        home: home.to_path_buf(),
        values,
        total,
        initial_done,
        local,
        external: cancel,
        stall: source.limits.stall,
        progress: &progress,
    };
    let values = watcher.run().await?;
    if let Err(error) = cleanup_parts(home, &unique, &package_hex).await {
        let done = watch::current_done(&values, total);
        progress(Progress { done, total });
        return Err(error);
    }
    let done = watch::current_done(&values, total);
    progress(Progress { done, total });
    Ok(())
}

/// Whether all layers and the gateway are present with their sizes; no hashing and no network.
pub fn is_complete(home: &Path, source: &Source) -> Result<bool, FetchError> {
    let manifest = match manifest::load_saved(home, source)? {
        Some(manifest) => manifest,
        None => return Ok(false),
    };
    let manifest_hex = digest_hex(&source.manifest_digest)?.to_owned();
    if !manifest.layers.is_empty() {
        let rel = pins::layer_dir_rel(&manifest_hex, &source.repository);
        if !files::dir_chain(home, &rel)? {
            return Ok(false);
        }
    }
    for layer in manifest.unique_layers() {
        let target = pins::layer_path(home, &manifest_hex, &source.repository, &layer.digest);
        match files::inspect(&target)? {
            Entry::File(len) if len == layer.size => {}
            Entry::File(_) | Entry::Missing => return Ok(false),
            Entry::Dir => return Err(FetchError::Blocked),
        }
    }
    if !files::dir_chain(home, Path::new("bin"))? {
        return Ok(false);
    }
    let gateway = pins::gateway_path(home);
    match files::inspect(&gateway)? {
        Entry::File(len) if len == source.gateway_size => Ok(true),
        Entry::File(_) | Entry::Missing => Ok(false),
        Entry::Dir => Err(FetchError::Blocked),
    }
}

async fn scan_part(part: &Path, size: u64) -> Result<u64, FetchError> {
    match files::inspect(part)? {
        Entry::Missing => Ok(0),
        Entry::Dir => Err(FetchError::Blocked),
        Entry::File(len) if len > size => {
            let _ = files::remove_regular(part).await?;
            Ok(0)
        }
        Entry::File(len) => Ok(len),
    }
}

async fn cleanup_parts(
    home: &Path,
    unique: &[manifest::Layer],
    package_hex: &str,
) -> Result<(), FetchError> {
    let mut allowed: BTreeSet<&str> = BTreeSet::new();
    for layer in unique {
        allowed.insert(layer.digest.as_str());
    }
    allowed.insert(package_hex);
    let dir = pins::download_dir(home);
    for name in files::read_dir_names(&dir)? {
        let Some(stem) = name.strip_suffix(".part") else {
            continue;
        };
        if allowed.contains(stem) {
            continue;
        }
        let path = dir.join(&name);
        match files::inspect(&path) {
            Ok(Entry::File(_)) => {
                let _ = files::remove_regular(&path).await?;
            }
            Ok(_) => {}
            Err(FetchError::Blocked) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}
