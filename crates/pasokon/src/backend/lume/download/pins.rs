//! Pinned Cua macOS image and gateway facts, the source description and paths.

use std::path::{Path, PathBuf};
use std::time::Duration;

/// The image registry base URL.
pub const IMAGE_REGISTRY: &str = "https://ghcr.io";
/// The image repository.
pub const IMAGE_REPOSITORY: &str = "trycua/macos";
/// The pinned OCI manifest digest.
pub const IMAGE_MANIFEST_DIGEST: &str =
    "sha256:7cb23670cad48a6723cf667bc63c444b83dc0c73756c23b614897127d5ba22ba";
/// The number of manifest layers.
pub const IMAGE_LAYER_COUNT: usize = 301;
/// The number of different layer blobs.
pub const IMAGE_UNIQUE_COUNT: usize = 67;
/// The pinned gateway package URL.
pub const PACKAGE_URL: &str = "https://github.com/trycua/cua/releases/download/cua-sdk-v0.36.21/cua-0.36.21-py3-none-macosx_11_0_arm64.whl";
/// The pinned gateway package size.
pub const PACKAGE_SIZE: u64 = 63_567_030;
/// The pinned gateway package SHA-256, lower-case hex.
pub const PACKAGE_SHA256: &str = "2ff3e248a894eb5b1f90cb38c603d886c882d4e875e60f29f98c29285a8f3c4c";
/// The gateway member path inside the package.
pub const GATEWAY_MEMBER: &str = "cua/bin/cua-netgw";
/// The pinned gateway size.
pub const GATEWAY_SIZE: u64 = 20_961_392;
/// The pinned gateway SHA-256, lower-case hex.
pub const GATEWAY_SHA256: &str = "2f5dc6653639f4f16d051fa2faa15247c89c0fa068c252065a38a59fe1edbf80";
/// Unpacked image bytes reserved before the download.
pub const UNPACK_BYTES: u64 = 35 * 1024 * 1024 * 1024;
/// Free bytes kept after the download and unpack.
pub const KEEP_FREE_BYTES: u64 = 5 * 1024 * 1024 * 1024;
/// Largest manifest body accepted.
pub const MAX_MANIFEST_BYTES: usize = 1024 * 1024;
/// Most layers accepted in one manifest.
pub const MAX_LAYERS: usize = 1000;
/// Largest layer size accepted.
pub const MAX_LAYER_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// Most redirects followed for one request.
pub const MAX_REDIRECTS: usize = 3;
/// Files downloaded at once.
pub const CONCURRENT_FILES: usize = 4;
/// Copy and write chunk size.
pub const CHUNK_BYTES: usize = 1024 * 1024;
/// Seconds before token expiry when a token is no longer reused.
pub const TOKEN_EARLY_SECS: u64 = 30;
/// Token lifetime in seconds when the answer has no `expires_in`.
pub const TOKEN_DEFAULT_SECS: u64 = 60;
/// Connect limit.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// Limit without any byte.
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(60);
/// Limit without any byte across all files before `Unreachable`.
pub const STALL_TIMEOUT: Duration = Duration::from_secs(600);
/// Limit for the gateway extraction member read.
pub const UNZIP_TIMEOUT: Duration = Duration::from_secs(30);
/// Progress update interval.
pub const PROGRESS_INTERVAL: Duration = Duration::from_millis(500);
/// Retry waits after errors.
pub const RETRY_WAITS: [Duration; 5] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
    Duration::from_secs(8),
    Duration::from_secs(15),
];

/// Time limits and retry waits; tests shorten them through `Source`.
#[derive(Clone, Debug)]
pub struct Limits {
    pub connect: Duration,
    pub idle: Duration,
    pub stall: Duration,
    pub unzip: Duration,
    pub retries: [Duration; 5],
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            connect: CONNECT_TIMEOUT,
            idle: IDLE_TIMEOUT,
            stall: STALL_TIMEOUT,
            unzip: UNZIP_TIMEOUT,
            retries: RETRY_WAITS,
        }
    }
}

/// Where the image and package come from and what is pinned.
#[derive(Clone, Debug)]
pub struct Source {
    pub registry: String,
    pub repository: String,
    pub manifest_digest: String,
    pub package_url: String,
    pub package_size: u64,
    pub package_sha256: String,
    pub gateway_member: String,
    pub gateway_size: u64,
    pub gateway_sha256: String,
    pub allow_plain_http: bool,
    /// Test override for the free bytes on `home`; `None` measures with `statvfs`.
    pub free_bytes: Option<u64>,
    pub limits: Limits,
}

impl Source {
    /// The real Cua macOS source with the pinned image and gateway.
    pub fn cua() -> Self {
        Self {
            registry: IMAGE_REGISTRY.to_string(),
            repository: IMAGE_REPOSITORY.to_string(),
            manifest_digest: IMAGE_MANIFEST_DIGEST.to_string(),
            package_url: PACKAGE_URL.to_string(),
            package_size: PACKAGE_SIZE,
            package_sha256: PACKAGE_SHA256.to_string(),
            gateway_member: GATEWAY_MEMBER.to_string(),
            gateway_size: GATEWAY_SIZE,
            gateway_sha256: GATEWAY_SHA256.to_string(),
            allow_plain_http: false,
            free_bytes: None,
            limits: Limits::default(),
        }
    }
}

pub(crate) fn download_dir(home: &Path) -> PathBuf {
    home.join("lume-download")
}

pub(crate) fn manifest_path(home: &Path) -> PathBuf {
    download_dir(home).join("manifest.json")
}

pub(crate) fn lock_path(home: &Path) -> PathBuf {
    download_dir(home).join("lock")
}

pub(crate) fn part_path(home: &Path, hex: &str) -> PathBuf {
    download_dir(home).join(format!("{hex}.part"))
}

pub(crate) fn repository_owner(repository: &str) -> &str {
    match repository.split_once('/') {
        Some((owner, _)) => owner,
        None => repository,
    }
}

pub(crate) fn layer_dir_rel(manifest_hex: &str, repository: &str) -> PathBuf {
    Path::new("lume-vms")
        .join("cache")
        .join("ghcr")
        .join(repository_owner(repository))
        .join(format!("sha256_{manifest_hex}"))
}

pub(crate) fn layer_path(
    home: &Path,
    manifest_hex: &str,
    repository: &str,
    layer_hex: &str,
) -> PathBuf {
    home.join(layer_dir_rel(manifest_hex, repository))
        .join(format!("sha256_{layer_hex}"))
}

pub(crate) fn gateway_path(home: &Path) -> PathBuf {
    home.join("bin").join("cua-netgw")
}

pub(crate) fn retry_wait(waits: &[Duration; 5], index: usize) -> Duration {
    match waits.get(index) {
        Some(delay) => *delay,
        None => match waits.last() {
            Some(delay) => *delay,
            None => Duration::ZERO,
        },
    }
}

pub(crate) fn next_wait_index(waits: &[Duration; 5], index: usize) -> usize {
    let next = index.saturating_add(1);
    if next >= waits.len() {
        waits.len().saturating_sub(1)
    } else {
        next
    }
}
