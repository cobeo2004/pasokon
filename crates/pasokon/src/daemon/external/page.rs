//! The five pinned viewer page files: names, types, hashes and their one fetch.

use std::sync::Arc;
use std::time::Duration;

use cua_spacesd_client::HttpCall;
use sha2::{Digest, Sha256};

use super::registry::ExternalViewers;
use crate::daemon::desktop::connection::Connection;

const MAX_PAGE_BYTES: usize = 1024 * 1024;
const FETCH_LIMIT: Duration = Duration::from_secs(15);

/// One pinned page file from Cua v0.36.21.
pub(crate) struct PageSpec {
    pub(crate) name: &'static str,
    pub(crate) content_type: &'static str,
}

/// The exact five files an external viewer page may load.
pub(crate) const PAGE_FILES: [PageSpec; 5] = [
    PageSpec {
        name: "index.html",
        content_type: "text/html; charset=utf-8",
    },
    PageSpec {
        name: "index.css",
        content_type: "text/css; charset=utf-8",
    },
    PageSpec {
        name: "viewer.js",
        content_type: "text/javascript; charset=utf-8",
    },
    PageSpec {
        name: "audioWorklet.js",
        content_type: "text/javascript; charset=utf-8",
    },
    PageSpec {
        name: "captureWorklet.js",
        content_type: "text/javascript; charset=utf-8",
    },
];

/// The pinned sha256 of the five Cua v0.36.21 page files.
pub(crate) const PINNED_HASHES: [&str; 5] = [
    "6373b22307c629bbb6811e3baaf046bcdcd0074fb87245a6ef79f5d3f0913228",
    "e4753e6ac86c2142a1912b79823c5edb2149dde8a69272d899df2b7713da921b",
    "229d32911abfe67e754a94f45ac78efa0c69d119f83b9b74f127f3287f78d855",
    "055d517c0328fdfe6899dfa502ca7e60fd750e02adca860f500a85d97769fe4f",
    "9cdafdbe7bb59622a9d0cdd63bfd4d9e87644c65210a9b7050e80aef2c4062b0",
];

/// The fetched page files, kept in memory for the daemon's life.
pub(crate) struct PageFiles {
    files: Vec<Vec<u8>>,
}

impl PageFiles {
    /// Returns the type and bytes of one pinned file.
    pub(crate) fn get(&self, name: &str) -> Option<(&'static str, &[u8])> {
        let spec = page_spec(name)?;
        let index = PAGE_FILES.iter().position(|entry| entry.name == name)?;
        let bytes = self.files.get(index)?;
        Some((spec.content_type, bytes.as_slice()))
    }
}

/// Looks up one of the five pinned names.
pub(crate) fn page_spec(name: &str) -> Option<&'static PageSpec> {
    PAGE_FILES.iter().find(|entry| entry.name == name)
}

/// Why page files could not be used.
pub(crate) enum PageError {
    WrongHash,
    Fetch,
}

impl ExternalViewers {
    /// Fetches and checks the five files once, or returns the cached copy.
    pub(crate) async fn page_files(
        &self,
        connection: &Connection,
    ) -> Result<Arc<PageFiles>, PageError> {
        if let Some(pages) = self.cached_pages() {
            return Ok(pages);
        }
        let _loading = self.page_load.lock().await;
        if let Some(pages) = self.cached_pages() {
            return Ok(pages);
        }
        let expected = self.expected_hashes();
        let fetch = async {
            let mut files = Vec::with_capacity(PAGE_FILES.len());
            for (index, spec) in PAGE_FILES.iter().enumerate() {
                let call = HttpCall {
                    method: "GET".to_string(),
                    path: format!("/viewer/{}", spec.name),
                    headers: Vec::new(),
                    body: Vec::new(),
                    timeout: Some(FETCH_LIMIT),
                    max_response_bytes: Some(MAX_PAGE_BYTES),
                };
                let reply = connection
                    .client()
                    .http(call)
                    .await
                    .map_err(|_| PageError::Fetch)?;
                if reply.status != 200 || reply.body.len() > MAX_PAGE_BYTES {
                    return Err(PageError::Fetch);
                }
                if hex(&Sha256::digest(&reply.body)) != expected[index] {
                    return Err(PageError::WrongHash);
                }
                files.push(reply.body);
            }
            Ok::<PageFiles, PageError>(PageFiles { files })
        };
        match tokio::time::timeout(FETCH_LIMIT, fetch).await {
            Ok(Ok(pages)) => {
                let pages = Arc::new(pages);
                if let Ok(mut cache) = self.pages.lock() {
                    *cache = Some(Arc::clone(&pages));
                }
                Ok(pages)
            }
            Ok(Err(error)) => Err(error),
            Err(_) => Err(PageError::Fetch),
        }
    }

    /// Returns the cached page files without fetching anything.
    pub(crate) fn cached_pages(&self) -> Option<Arc<PageFiles>> {
        self.pages.lock().ok().and_then(|guard| guard.clone())
    }
}

fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        text.push(HEX[(byte >> 4) as usize] as char);
        text.push(HEX[(byte & 0x0f) as usize] as char);
    }
    text
}
