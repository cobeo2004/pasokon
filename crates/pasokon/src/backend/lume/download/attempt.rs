//! One attempt at a file: check the part, one ranged request, hash while writing.

use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

use super::blob::{FileContext, FilePlan, Outcome, discard, finish, received, set_progress};
use super::error::{AttemptError, FetchError};
use super::files::{self, Entry};
use super::pins;
use super::store;

pub(crate) async fn try_file(ctx: &FileContext, plan: &FilePlan) -> Result<Outcome, AttemptError> {
    let layer_target = match &plan.destination {
        super::blob::Destination::Layer { target } => Some(target.as_path()),
        super::blob::Destination::Package => None,
    };
    if let Some(target) = layer_target {
        match files::inspect(target).map_err(AttemptError::Fatal)? {
            Entry::File(len) if len == plan.size => {
                set_progress(ctx, plan, plan.size);
                return Ok(Outcome::Done);
            }
            Entry::File(_) | Entry::Missing => {}
            Entry::Dir => return Err(AttemptError::Fatal(FetchError::Blocked)),
        }
    }
    let mut have: u64;
    let mut hasher: Sha256;
    let mut new_bytes = false;
    match files::inspect(&plan.part).map_err(AttemptError::Fatal)? {
        Entry::Missing => {
            have = 0;
            hasher = Sha256::new();
        }
        Entry::Dir => return Err(AttemptError::Fatal(FetchError::Blocked)),
        Entry::File(len) if len > plan.size => {
            discard(ctx, plan).await?;
            have = 0;
            hasher = Sha256::new();
        }
        Entry::File(len) if len == plan.size => {
            let got = store::hash_file(&plan.part, &ctx.cancel).await?;
            if got == plan.hex {
                finish(plan).await?;
                set_progress(ctx, plan, plan.size);
                return Ok(Outcome::Done);
            }
            discard(ctx, plan).await?;
            return Ok(Outcome::WrongHash { new_bytes: false });
        }
        Entry::File(len) => {
            // What was hashed, not `len`: a write of a cancelled download may still have landed.
            (hasher, have) = store::hash_state(&plan.part, &ctx.cancel).await?;
            if have != len {
                return Ok(Outcome::Retry { new_bytes: false });
            }
            set_progress(ctx, plan, have);
        }
    }
    let range = Some(have);
    let response = ctx
        .registry
        .get(&plan.url, None, range, plan.auth, &ctx.cancel)
        .await?;
    let status = response.status().as_u16();
    match status {
        200 => {
            if have > 0 {
                discard(ctx, plan).await?;
                have = 0;
                hasher = Sha256::new();
            }
        }
        206 => {
            let header = response
                .headers()
                .get(reqwest::header::CONTENT_RANGE)
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned);
            let valid = match header.as_deref() {
                Some(value) => content_range_ok(value, have, plan.size),
                None => false,
            };
            if !valid {
                discard(ctx, plan).await?;
                return Ok(Outcome::Retry { new_bytes: false });
            }
        }
        416 => {
            discard(ctx, plan).await?;
            return Ok(Outcome::Retry { new_bytes: false });
        }
        _ => return Ok(Outcome::Retry { new_bytes: false }),
    }
    let std_file = if have == 0 {
        files::open_create(&plan.part).map_err(AttemptError::Fatal)?
    } else {
        files::open_append(&plan.part).map_err(AttemptError::Fatal)?
    };
    let mut file = tokio::fs::File::from_std(std_file);
    let mut response = response;
    loop {
        let chunk = tokio::select! {
            _ = ctx.cancel.cancelled() => return Err(AttemptError::Fatal(FetchError::Cancelled)),
            result = response.chunk() => match result {
                Ok(Some(chunk)) => chunk,
                Ok(None) => break,
                Err(_) => {
                    drop(file);
                    return Ok(Outcome::Retry { new_bytes });
                }
            },
        };
        if chunk.is_empty() {
            continue;
        }
        received(ctx);
        let mut offset = 0usize;
        while offset < chunk.len() {
            let room = plan.size.saturating_sub(have);
            if room == 0 {
                // As a wrong hash: a server that always sends more would be asked for ever.
                drop(file);
                discard(ctx, plan).await?;
                return Ok(Outcome::WrongHash { new_bytes: true });
            }
            let remaining = chunk.len().saturating_sub(offset);
            let piece_len = remaining.min(room as usize).min(pins::CHUNK_BYTES);
            let piece = &chunk[offset..offset.saturating_add(piece_len)];
            file.write_all(piece)
                .await
                .map_err(|err| AttemptError::Fatal(FetchError::from_io(&err)))?;
            file.flush()
                .await
                .map_err(|err| AttemptError::Fatal(FetchError::from_io(&err)))?;
            hasher.update(piece);
            have = have.saturating_add(piece_len as u64);
            new_bytes = true;
            offset = offset.saturating_add(piece_len);
            set_progress(ctx, plan, have);
        }
    }
    if have < plan.size {
        drop(file);
        return Ok(Outcome::Retry { new_bytes });
    }
    file.sync_all()
        .await
        .map_err(|err| AttemptError::Fatal(FetchError::from_io(&err)))?;
    drop(file);
    let got = store::hex(&hasher.finalize());
    // The hash covers what came; the length says that nothing else is in the file.
    let whole = files::inspect(&plan.part).map_err(AttemptError::Fatal)? == Entry::File(plan.size);
    if got != plan.hex || !whole {
        discard(ctx, plan).await?;
        return Ok(Outcome::WrongHash { new_bytes });
    }
    finish(plan).await?;
    set_progress(ctx, plan, plan.size);
    Ok(Outcome::Done)
}

fn content_range_ok(value: &str, have: u64, size: u64) -> bool {
    let Some(rest) = value.trim().strip_prefix("bytes ") else {
        return false;
    };
    let Some((span, total)) = rest.split_once('/') else {
        return false;
    };
    let Some((start, end)) = span.split_once('-') else {
        return false;
    };
    let Ok(start) = start.trim().parse::<u64>() else {
        return false;
    };
    let Ok(end) = end.trim().parse::<u64>() else {
        return false;
    };
    let Ok(total) = total.trim().parse::<u64>() else {
        return false;
    };
    start == have && end >= start && end < size && total == size
}
