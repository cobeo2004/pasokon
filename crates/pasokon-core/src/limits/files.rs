//! File size checks.

use super::Limits;
use crate::shared::{CoreError, ErrorCode};

/// Checks that a file transfer is within the configured byte limit.
pub fn check_file_size(bytes: u64, limits: &Limits) -> Result<(), CoreError> {
    if bytes > limits.max_file_bytes {
        Err(CoreError::new(
            ErrorCode::FileTooLarge,
            "The file is too large.",
        ))
    } else {
        Ok(())
    }
}
