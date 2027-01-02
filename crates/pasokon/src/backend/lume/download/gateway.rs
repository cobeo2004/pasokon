//! The gateway program from Cua's pinned package.

use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;

use sha2::{Digest, Sha256};
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

use super::blob::{self, Destination, FileContext, FilePlan};
use super::error::FetchError;
use super::files::{self, Entry};
use super::manifest::bare_hex;
use super::pins::{self, Source};
use super::registry::Registry;
use super::store;

pub(crate) async fn existing_good(
    home: &Path,
    source: &Source,
    cancel: &CancellationToken,
) -> Result<bool, FetchError> {
    let expected = bare_hex(&source.gateway_sha256)?;
    let path = pins::gateway_path(home);
    let len = match files::inspect(&path)? {
        Entry::Missing => return Ok(false),
        Entry::File(len) => len,
        Entry::Dir => return Err(FetchError::Blocked),
    };
    if len != source.gateway_size {
        return Ok(false);
    }
    let digest = store::hash_file(&path, cancel).await?;
    if digest != expected {
        return Ok(false);
    }
    files::set_mode(&path, files::mode_executable())?;
    Ok(true)
}

pub(crate) async fn extract(
    home: &Path,
    source: &Source,
    package_path: &Path,
    cancel: &CancellationToken,
) -> Result<(), FetchError> {
    let expected_hash = bare_hex(&source.gateway_sha256)?.to_owned();
    let target = pins::gateway_path(home);
    match files::inspect(&target)? {
        Entry::Dir => return Err(FetchError::Blocked),
        Entry::File(_) | Entry::Missing => {}
    }
    let Some(bin_dir) = target.parent() else {
        return Err(FetchError::Io);
    };
    files::ensure_dir(bin_dir)?;
    let expected = source.gateway_size;
    let child = Command::new("/usr/bin/unzip")
        .arg("-p")
        .arg(package_path)
        .arg(&source.gateway_member)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| FetchError::Io)?;
    let read = async move {
        let mut child = child;
        let Some(mut stdout) = child.stdout.take() else {
            return Err(FetchError::Io);
        };
        let mut out = Vec::new();
        let mut buf = vec![0u8; 64 * 1024];
        let limit = expected.saturating_add(1);
        let mut remaining = limit;
        while remaining > 0 {
            let want = if remaining < buf.len() as u64 {
                remaining as usize
            } else {
                buf.len()
            };
            let count = stdout
                .read(&mut buf[..want])
                .await
                .map_err(|_| FetchError::Io)?;
            if count == 0 {
                break;
            }
            out.extend_from_slice(&buf[..count]);
            remaining = remaining.saturating_sub(count as u64);
        }
        if out.len() as u64 > expected {
            let _ = child.kill().await;
            let _ = child.wait().await;
            return Err(FetchError::Corrupt);
        }
        let status = child.wait().await.map_err(|_| FetchError::Io)?;
        if !status.success() {
            return Err(FetchError::Corrupt);
        }
        if out.len() as u64 != expected {
            return Err(FetchError::Corrupt);
        }
        let got = store::hex(&Sha256::digest(&out));
        if got != expected_hash {
            return Err(FetchError::Corrupt);
        }
        Ok(out)
    };
    let bytes = tokio::select! {
        _ = cancel.cancelled() => return Err(FetchError::Cancelled),
        result = tokio::time::timeout(source.limits.unzip, read) => match result {
            Ok(inner) => inner?,
            Err(_) => return Err(FetchError::Io),
        },
    };
    store::write_atomic(
        bin_dir,
        &target,
        "cua-netgw",
        &bytes,
        files::mode_executable(),
    )
    .await?;
    match files::inspect(package_path)? {
        Entry::Missing => {}
        Entry::File(_) => {
            let _ = files::remove_regular(package_path).await?;
        }
        Entry::Dir => return Err(FetchError::Blocked),
    }
    Ok(())
}

/// Downloads the pinned package, extracts the gateway and deletes the package; used by the live test.
pub async fn fetch(
    home: &Path,
    source: &Source,
    cancel: CancellationToken,
) -> Result<(), FetchError> {
    files::ensure_dir_under(home, Path::new("lume-download"))?;
    files::ensure_dir_under(home, Path::new("bin"))?;
    if existing_good(home, source, &cancel).await? {
        return Ok(());
    }
    let pkg_hex = bare_hex(&source.package_sha256)?.to_owned();
    let registry = Arc::new(Registry::new(source)?);
    let ctx = FileContext {
        registry,
        source: Arc::new(source.clone()),
        cancel: cancel.clone(),
        updates: None,
    };
    let plan = FilePlan {
        id: None,
        url: source.package_url.clone(),
        hex: pkg_hex.clone(),
        size: source.package_size,
        part: pins::part_path(home, &pkg_hex),
        destination: Destination::Package,
        auth: false,
    };
    blob::fetch_file(&ctx, &plan).await?;
    extract(home, source, &plan.part, &cancel).await
}
