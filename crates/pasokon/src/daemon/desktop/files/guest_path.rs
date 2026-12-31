//! Validation of paths on the desktop.

use pasokon_core::CoreError;

use super::super::errors;

pub(crate) const MAX_PATH_BYTES: usize = 4_096;

/// Checks that a desktop path is absolute, bounded and has no NUL.
pub(crate) fn validate(path: &str) -> Result<(), CoreError> {
    if path.len() > MAX_PATH_BYTES || path.contains('\0') || !path.starts_with('/') {
        return Err(errors::invalid_input());
    }
    Ok(())
}
