//! Listing one level of a desktop folder.

use std::collections::BTreeSet;

use cua_spacesd_client::pb;
use pasokon_core::CoreError;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::call::Call;
use super::super::errors;
use super::guest_path;
use crate::daemon::server::agent::{SpaceSpec, parse_args, resolve_space};

const MAX_ENTRIES: usize = 1_000;
const MAX_PAGES: usize = 20;
const PAGE_SIZE: u32 = 1_000;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ListArgs {
    /// The absolute folder path on the desktop, at most 4096 bytes
    #[schemars(length(max = guest_path::MAX_PATH_BYTES))]
    path: String,
}

pub(crate) async fn fs_list(
    call: &Call,
    space: &SpaceSpec,
    raw: Value,
) -> Result<Value, CoreError> {
    let args: ListArgs = parse_args(raw)?;
    guest_path::validate(&args.path)?;
    let id = resolve_space(call, space).await?;
    let path = args.path;
    call.read(id, move |connection| async move {
        let limit = connection.timeouts().request;
        let client = connection.client().clone();
        let entry = connection
            .request_file(limit, || {
                let client = client.clone();
                let path = path.clone();
                async move { client.stat(&path).await }
            })
            .await?;
        match pb::FileType::try_from(entry.r#type) {
            Ok(pb::FileType::Directory) => {}
            _ => return Err(errors::not_folder()),
        }
        let mut collected: Vec<pb::EntryInfo> = Vec::new();
        let mut token = String::new();
        let mut truncated = false;
        let mut pages = 0usize;
        let mut seen = BTreeSet::new();
        loop {
            let request = pb::ListDirRequest {
                path: path.clone(),
                depth: 1,
                include_hidden: true,
                page_size: PAGE_SIZE,
                page_token: token.clone(),
                xattr_namespace: String::new(),
                run_as: String::new(),
            };
            let response = connection
                .request_file(limit, || {
                    let client = client.clone();
                    async move { client.filesystem().list_dir(request).await }
                })
                .await?
                .into_inner();
            pages += 1;
            let mut overflow = false;
            for entry in response.entries {
                if collected.len() >= MAX_ENTRIES {
                    overflow = true;
                    break;
                }
                collected.push(entry);
            }
            if overflow {
                truncated = true;
                break;
            }
            if collected.len() >= MAX_ENTRIES {
                truncated = !response.next_page_token.is_empty();
                break;
            }
            if response.next_page_token.is_empty() {
                break;
            }
            if !seen.insert(response.next_page_token.clone()) {
                return Err(errors::desktop_failed());
            }
            if pages >= MAX_PAGES {
                truncated = true;
                break;
            }
            token = response.next_page_token;
        }
        collected.sort_by(|left, right| left.name.cmp(&right.name));
        let entries: Vec<Value> = collected
            .iter()
            .map(|entry| {
                json!({
                    "name": entry.name,
                    "type": kind(entry.r#type),
                    "size": entry.size,
                    "modifiedAt": modified_ms(entry),
                })
            })
            .collect();
        Ok(json!({"entries": entries, "truncated": truncated}))
    })
    .await
}

fn kind(raw: i32) -> &'static str {
    match pb::FileType::try_from(raw) {
        Ok(pb::FileType::File) => "file",
        Ok(pb::FileType::Directory) => "folder",
        Ok(pb::FileType::Symlink) => "link",
        _ => "other",
    }
}

fn modified_ms(entry: &pb::EntryInfo) -> Option<i64> {
    let timestamp = entry.modified_at.as_ref()?;
    timestamp
        .seconds
        .checked_mul(1_000)?
        .checked_add(i64::from(timestamp.nanos) / 1_000_000)
}
