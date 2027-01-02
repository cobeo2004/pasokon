//! The project size limit rule.

use crate::limits::Limits;
use crate::shared::{CoreError, ErrorCode};

const MB: u64 = 1_048_576;

/// Refuses a project over the file count or byte limit.
pub fn check_project_size(
    files: u64,
    bytes: u64,
    more: bool,
    limits: &Limits,
) -> Result<(), CoreError> {
    if !more && files <= limits.sync_max_files && bytes <= limits.sync_max_bytes {
        return Ok(());
    }
    let more = if more { "more than " } else { "" };
    let bytes_mb = bytes.div_ceil(MB);
    let limit_mb = limits.sync_max_bytes.div_ceil(MB);
    Err(CoreError::new(
        ErrorCode::SyncTooLarge,
        format!(
            "This project has {more}{files} files and {bytes_mb} MB. The limit is {} files and {limit_mb} MB.",
            limits.sync_max_files
        ),
    ))
}
