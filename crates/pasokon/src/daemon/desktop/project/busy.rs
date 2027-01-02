//! One project sync at a time per computer.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use pasokon_core::{CoreError, SpaceId};

use super::errors;

fn busy() -> &'static Mutex<HashSet<SpaceId>> {
    static BUSY: OnceLock<Mutex<HashSet<SpaceId>>> = OnceLock::new();
    BUSY.get_or_init(|| Mutex::new(HashSet::new()))
}

fn lock() -> MutexGuard<'static, HashSet<SpaceId>> {
    match busy().lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

/// Keeps a sync's place in the set until it is dropped.
pub(crate) struct Guard {
    id: SpaceId,
}

impl Drop for Guard {
    fn drop(&mut self) {
        lock().remove(&self.id);
    }
}

/// Claims the one project slot for a computer, else answers `space_busy`.
pub(crate) fn acquire(id: SpaceId) -> Result<Arc<Guard>, CoreError> {
    let mut set = lock();
    if !set.insert(id) {
        return Err(errors::busy());
    }
    Ok(Arc::new(Guard { id }))
}
