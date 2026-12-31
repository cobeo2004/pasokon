//! The state file store: atomic saves and broken files set aside.

use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use pasokon_core::{CoreError, ErrorCode, State};

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

/// The result of loading the state file.
pub struct Loaded {
    /// The loaded state, or an empty state when nothing could be read.
    pub state: State,
    /// Where a refused state file was moved, if one was found.
    pub set_aside: Option<PathBuf>,
}

impl fmt::Debug for Loaded {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Loaded")
            .field("state", &"[private]")
            .field("set_aside", &self.set_aside)
            .finish()
    }
}

/// Reads and writes the daemon's state file.
pub struct Store {
    path: PathBuf,
}

impl Store {
    /// Creates a store for the state file at `path`.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// Returns the folder that holds the state file.
    pub(crate) fn directory(&self) -> &Path {
        match self.path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent,
            _ => Path::new("."),
        }
    }

    /// Loads the saved state, setting aside a file that core refuses.
    pub fn load(&self) -> Result<Loaded, CoreError> {
        let bytes = match std::fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Loaded {
                    state: State::new(),
                    set_aside: None,
                });
            }
            Err(_) => return Err(read_failed()),
        };
        let parsed = match std::str::from_utf8(&bytes) {
            Ok(text) => State::load(text),
            Err(_) => Err(read_failed()),
        };
        match parsed {
            Ok(state) => Ok(Loaded {
                state,
                set_aside: None,
            }),
            Err(_) => {
                let target = self.set_aside_path();
                std::fs::rename(&self.path, &target).map_err(|_| read_failed())?;
                Ok(Loaded {
                    state: State::new(),
                    set_aside: Some(target),
                })
            }
        }
    }

    /// Saves the state atomically through a synced temp file in the same folder.
    pub fn save(&self, state: &State) -> Result<(), CoreError> {
        let json = state.to_json()?;
        let parent = match self.path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent,
            _ => Path::new("."),
        };
        let (temp, file) = open_temp(parent)?;
        let mut file = file;
        let written = write_and_sync(&mut file, json.as_bytes());
        drop(file);
        let result = match written {
            Ok(()) => match std::fs::rename(&temp, &self.path) {
                Ok(()) => {
                    let _ = sync_folder(parent);
                    Ok(())
                }
                Err(_) => Err(write_failed()),
            },
            Err(error) => Err(error),
        };
        if result.is_err() {
            let _ = std::fs::remove_file(&temp);
        }
        result
    }

    fn set_aside_path(&self) -> PathBuf {
        let parent = match self.path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent,
            _ => Path::new("."),
        };
        let mut millis = system_millis();
        loop {
            let candidate = parent.join(format!("state.broken-{millis}.json"));
            if !candidate.exists() {
                return candidate;
            }
            millis = millis.saturating_add(1);
        }
    }
}

fn system_millis() -> u128 {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(duration) => duration.as_millis(),
        Err(_) => 0,
    }
}

fn open_temp(parent: &Path) -> Result<(PathBuf, File), CoreError> {
    for _ in 0..32 {
        let number = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let path = parent.join(format!(".state.tmp-{}-{number}", std::process::id()));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&path) {
            Ok(file) => {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let permissions = std::fs::Permissions::from_mode(0o600);
                    if file.set_permissions(permissions).is_err() {
                        let _ = std::fs::remove_file(&path);
                        return Err(write_failed());
                    }
                }
                return Ok((path, file));
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return Err(write_failed()),
        }
    }
    Err(write_failed())
}

fn write_and_sync(file: &mut File, bytes: &[u8]) -> Result<(), CoreError> {
    file.write_all(bytes).map_err(|_| write_failed())?;
    file.sync_all().map_err(|_| write_failed())
}

fn sync_folder(parent: &Path) -> Result<(), CoreError> {
    let folder = File::open(parent).map_err(|_| write_failed())?;
    folder.sync_all().map_err(|_| write_failed())
}

fn read_failed() -> CoreError {
    CoreError::new(
        ErrorCode::BackendFailed,
        "The state file could not be read.",
    )
}

fn write_failed() -> CoreError {
    CoreError::new(
        ErrorCode::BackendFailed,
        "The state file could not be written.",
    )
}
