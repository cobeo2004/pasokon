//! The single-instance daemon lock file.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::Path;
use std::time::{Duration, Instant};

use pasokon_core::{CoreError, ErrorCode};

const WAIT: Duration = Duration::from_secs(10);
const STEP: Duration = Duration::from_millis(200);

/// A held `daemon.lock` file, released when dropped or the process ends.
pub struct Lock {
    _file: File,
}

/// Opens `daemon.lock` with mode 0600 and takes its exclusive lock.
pub fn acquire(path: &Path) -> Result<Lock, CoreError> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(path).map_err(|_| lock_error())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let permissions = std::fs::Permissions::from_mode(0o600);
        file.set_permissions(permissions)
            .map_err(|_| lock_error())?;
    }
    let deadline = Instant::now() + WAIT;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(Lock { _file: file }),
            Err(TryLockError::WouldBlock) => {
                if Instant::now() >= deadline {
                    return Err(already_running());
                }
                std::thread::sleep(STEP);
            }
            Err(TryLockError::Error(_)) => return Err(lock_error()),
        }
    }
}

fn already_running() -> CoreError {
    CoreError::new(
        ErrorCode::BackendFailed,
        "Another pasokon service is already running.",
    )
}

fn lock_error() -> CoreError {
    CoreError::new(
        ErrorCode::BackendFailed,
        "The service lock could not be used.",
    )
}
