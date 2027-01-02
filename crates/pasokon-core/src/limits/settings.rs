//! User-configurable limits and their validation.

use crate::shared::{CoreError, ErrorCode};
use serde::{Deserialize, Serialize};

/// User-configurable limits for Spaces and file transfers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limits {
    /// The maximum number of Spaces running at once.
    pub max_running: u32,
    /// Memory per Docker desktop, in MB.
    pub memory_mb: u64,
    /// Minutes without activity before a Space is paused.
    pub idle_suspend_minutes: u32,
    /// Default takeover request timeout, in seconds.
    pub takeover_timeout_s: u32,
    /// How long an agent waits for a person, in seconds.
    pub human_wait_s: u32,
    /// Maximum file transfer size, in bytes.
    pub max_file_bytes: u64,
    /// Maximum project sync size, in bytes.
    pub sync_max_bytes: u64,
    /// Maximum number of files in a project sync.
    pub sync_max_files: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_running: 3,
            memory_mb: 2048,
            idle_suspend_minutes: 30,
            takeover_timeout_s: 900,
            human_wait_s: 10,
            max_file_bytes: 10_485_760,
            sync_max_bytes: 104_857_600,
            sync_max_files: 5_000,
        }
    }
}

impl Limits {
    /// Checks that every limit is inside its allowed range.
    pub fn validate(&self) -> Result<(), CoreError> {
        ensure_range("max_running", u64::from(self.max_running), 1, 10)?;
        ensure_range("memory_mb", self.memory_mb, 1024, 16_384)?;
        ensure_range(
            "idle_suspend_minutes",
            u64::from(self.idle_suspend_minutes),
            1,
            1440,
        )?;
        ensure_range(
            "takeover_timeout_s",
            u64::from(self.takeover_timeout_s),
            1,
            3600,
        )?;
        ensure_range("human_wait_s", u64::from(self.human_wait_s), 0, 60)?;
        ensure_range("max_file_bytes", self.max_file_bytes, 1, 104_857_600)?;
        ensure_range(
            "sync_max_bytes",
            self.sync_max_bytes,
            1_048_576,
            1_073_741_824,
        )?;
        ensure_range("sync_max_files", self.sync_max_files, 1, 50_000)?;
        Ok(())
    }
}

fn ensure_range(field: &str, value: u64, min: u64, max: u64) -> Result<(), CoreError> {
    if value < min || value > max {
        return Err(CoreError::new(
            ErrorCode::InvalidInput,
            format!("{field} must be between {min} and {max}."),
        ));
    }
    Ok(())
}
