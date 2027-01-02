//! Reading a saved Space's own console logs without changing any hub state.

use pasokon_core::{CoreError, ErrorCode, SpaceId};

use crate::backend::SpaceLogs;

use super::remote::refuse_remote_logs;
use super::state::{Hub, ensure_open};
use super::types::space_not_found_error;

impl Hub {
    /// Returns the last lines of a saved Space's console, or an empty answer when its
    /// container does not exist yet or is gone.
    pub async fn logs(&self, id: SpaceId) -> Result<SpaceLogs, CoreError> {
        {
            let inner = self.lock();
            ensure_open(&inner)?;
            if !inner.state.spaces.contains_key(&id) {
                return Err(space_not_found_error());
            }
            refuse_remote_logs(&inner, id)?;
        }
        match self.backend.logs(id).await {
            Ok(logs) => Ok(logs),
            Err(error) if error.code == ErrorCode::SpaceNotFound => Ok(SpaceLogs::default()),
            Err(error) => Err(error),
        }
    }
}
