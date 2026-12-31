//! Settings changes on the hub: limits and the MCP tool mode.

use std::path::Path;

use pasokon_core::{CoreError, Limits};

use crate::mcp::Mode;

use super::state::{Hub, ensure_open};

impl Hub {
    /// Returns the folder that holds daemon files.
    pub(crate) fn data_dir(&self) -> &Path {
        self.store.directory()
    }

    /// Sets the MCP tool mode before the server accepts settings changes.
    pub fn set_mcp_mode(&self, mode: Mode) {
        self.lock().mcp_mode = mode;
    }

    /// Validates and installs new limits for the next check.
    pub fn set_limits(&self, limits: Limits) -> Result<(), CoreError> {
        limits.validate()?;
        let mut inner = self.lock();
        ensure_open(&inner)?;
        inner.limits = limits;
        drop(inner);
        self.bump();
        Ok(())
    }

    /// Validates and installs new limits and MCP mode; answers whether the mode changed.
    pub fn set_settings(&self, limits: Limits, mcp_mode: Mode) -> Result<bool, CoreError> {
        limits.validate()?;
        let mut inner = self.lock();
        ensure_open(&inner)?;
        let changed = inner.mcp_mode != mcp_mode;
        inner.limits = limits;
        inner.mcp_mode = mcp_mode;
        drop(inner);
        self.bump();
        Ok(changed)
    }
}
