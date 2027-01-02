//! Get, check, save and read the pinned image manifest.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio_util::sync::CancellationToken;

use super::error::{AttemptError, FetchError};
use super::files;
use super::pins::{self, Source};
use super::registry::Registry;
use super::store;

const ACCEPT_MANIFEST: &str = "application/vnd.oci.image.manifest.v1+json";

/// One layer entry of the image manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layer {
    /// The layer digest hex without the `sha256:` prefix.
    pub digest: String,
    /// The layer size in bytes.
    pub size: u64,
}

/// The parsed image manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    pub layers: Vec<Layer>,
}

impl Manifest {
    /// The different layers in manifest order; a digest appears once.
    pub fn unique_layers(&self) -> Vec<Layer> {
        let mut out: Vec<Layer> = Vec::new();
        for layer in &self.layers {
            if !out.iter().any(|seen| seen.digest == layer.digest) {
                out.push(layer.clone());
            }
        }
        out
    }
}

#[derive(Deserialize)]
struct RawManifest {
    layers: Vec<RawLayer>,
}

#[derive(Deserialize)]
struct RawLayer {
    digest: String,
    size: u64,
}

/// Checks a `sha256:` digest and returns its lower-case hex part.
pub(crate) fn digest_hex(text: &str) -> Result<&str, FetchError> {
    match text.strip_prefix("sha256:") {
        Some(hex) => bare_hex(hex),
        None => Err(FetchError::Corrupt),
    }
}

/// Checks 64 lower-case hex characters.
pub(crate) fn bare_hex(text: &str) -> Result<&str, FetchError> {
    if text.len() == 64
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        Ok(text)
    } else {
        Err(FetchError::Corrupt)
    }
}

pub(crate) fn parse_manifest(bytes: &[u8], expected_hex: &str) -> Result<Manifest, FetchError> {
    let digest = Sha256::digest(bytes);
    if store::hex(&digest) != expected_hex {
        return Err(FetchError::Corrupt);
    }
    let raw: RawManifest = serde_json::from_slice(bytes).map_err(|_| FetchError::Corrupt)?;
    if raw.layers.len() > pins::MAX_LAYERS {
        return Err(FetchError::Corrupt);
    }
    let mut seen: BTreeMap<String, u64> = BTreeMap::new();
    let mut layers = Vec::with_capacity(raw.layers.len());
    for layer in raw.layers {
        let hex = digest_hex(&layer.digest)?;
        if layer.size == 0 || layer.size > pins::MAX_LAYER_BYTES {
            return Err(FetchError::Corrupt);
        }
        match seen.get(hex) {
            Some(previous) if *previous != layer.size => return Err(FetchError::Corrupt),
            Some(_) => {}
            None => {
                seen.insert(hex.to_owned(), layer.size);
            }
        }
        layers.push(Layer {
            digest: hex.to_owned(),
            size: layer.size,
        });
    }
    Ok(Manifest { layers })
}

/// Reads a saved manifest and checks its hash and shape; `None` when it is missing or unusable.
pub(crate) fn load_saved(home: &Path, source: &Source) -> Result<Option<Manifest>, FetchError> {
    let expected = digest_hex(&source.manifest_digest)?.to_owned();
    if !files::dir_chain(home, Path::new("lume-download"))? {
        return Ok(None);
    }
    let Some(bytes) = store::read_limited(&pins::manifest_path(home), pins::MAX_MANIFEST_BYTES)?
    else {
        return Ok(None);
    };
    if bytes.len() > pins::MAX_MANIFEST_BYTES {
        return Ok(None);
    }
    match parse_manifest(&bytes, &expected) {
        Ok(manifest) => Ok(Some(manifest)),
        Err(FetchError::Corrupt) => Ok(None),
        Err(other) => Err(other),
    }
}

/// Reads the saved manifest or fetches, checks and saves it.
pub async fn get(
    home: &Path,
    source: &Source,
    cancel: CancellationToken,
) -> Result<Manifest, FetchError> {
    let registry = Arc::new(Registry::new(source)?);
    get_with(home, source, &registry, cancel).await
}

pub(crate) async fn get_with(
    home: &Path,
    source: &Source,
    registry: &Registry,
    cancel: CancellationToken,
) -> Result<Manifest, FetchError> {
    if cancel.is_cancelled() {
        return Err(FetchError::Cancelled);
    }
    let expected = digest_hex(&source.manifest_digest)?.to_owned();
    files::ensure_dir_under(home, Path::new("lume-download"))?;
    if let Some(manifest) = load_saved(home, source)? {
        return Ok(manifest);
    }
    let url = format!(
        "{}/v2/{}/manifests/{}",
        source.registry.trim_end_matches('/'),
        source.repository,
        source.manifest_digest
    );
    let mut wait_index = 0usize;
    let mut last_byte = Instant::now();
    loop {
        if cancel.is_cancelled() {
            return Err(FetchError::Cancelled);
        }
        let before = last_byte;
        match fetch_once(&url, &expected, registry, &cancel, &mut last_byte).await {
            Ok((manifest, bytes)) => {
                store::write_atomic(
                    &pins::download_dir(home),
                    &pins::manifest_path(home),
                    "manifest",
                    &bytes,
                    files::mode_private(),
                )
                .await?;
                return Ok(manifest);
            }
            Err(AttemptError::Fatal(error)) => return Err(error),
            Err(AttemptError::Retry) => {
                if last_byte > before {
                    wait_index = 0;
                }
                if last_byte.elapsed() >= source.limits.stall {
                    return Err(FetchError::Unreachable);
                }
                let wait = pins::retry_wait(&source.limits.retries, wait_index);
                wait_index = pins::next_wait_index(&source.limits.retries, wait_index);
                tokio::select! {
                    _ = cancel.cancelled() => return Err(FetchError::Cancelled),
                    _ = tokio::time::sleep(wait) => {}
                }
            }
        }
    }
}

async fn fetch_once(
    url: &str,
    expected_hex: &str,
    registry: &Registry,
    cancel: &CancellationToken,
    last_byte: &mut Instant,
) -> Result<(Manifest, Vec<u8>), AttemptError> {
    let mut response = registry
        .get(url, Some(ACCEPT_MANIFEST), None, true, cancel)
        .await?;
    if response.status().as_u16() != 200 {
        return Err(AttemptError::Retry);
    }
    if let Some(length) = response.content_length()
        && length > pins::MAX_MANIFEST_BYTES as u64
    {
        return Err(AttemptError::Fatal(FetchError::Corrupt));
    }
    let mut body = Vec::new();
    loop {
        let chunk = tokio::select! {
            _ = cancel.cancelled() => return Err(AttemptError::Fatal(FetchError::Cancelled)),
            result = response.chunk() => match result {
                Ok(Some(chunk)) => chunk,
                Ok(None) => break,
                Err(_) => return Err(AttemptError::Retry),
            },
        };
        if chunk.is_empty() {
            continue;
        }
        *last_byte = Instant::now();
        if body.len().saturating_add(chunk.len()) > pins::MAX_MANIFEST_BYTES {
            return Err(AttemptError::Fatal(FetchError::Corrupt));
        }
        body.extend_from_slice(&chunk);
    }
    let manifest = parse_manifest(&body, expected_hex).map_err(AttemptError::Fatal)?;
    Ok((manifest, body))
}
