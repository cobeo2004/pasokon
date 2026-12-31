//! Atomic private file writes through a synced temporary file and a rename.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

/// Writes `bytes` to `dir/name` atomically with mode 0600.
pub(crate) fn write(dir: &Path, name: &str, bytes: &[u8]) -> Result<(), ()> {
    let path = dir.join(name);
    let (temp, mut file) = open_temp(dir, name)?;
    let written = write_and_sync(&mut file, bytes);
    drop(file);
    let result = match written {
        Ok(()) => match std::fs::rename(&temp, &path) {
            Ok(()) => {
                let _ = sync_folder(dir);
                Ok(())
            }
            Err(_) => Err(()),
        },
        Err(error) => Err(error),
    };
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}

fn open_temp(parent: &Path, name: &str) -> Result<(PathBuf, File), ()> {
    let prefix = match name.strip_suffix(".json") {
        Some(prefix) => prefix,
        None => name,
    };
    for _ in 0..32 {
        let number = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let path = parent.join(format!(".{prefix}.tmp-{}-{number}", std::process::id()));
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
                        return Err(());
                    }
                }
                return Ok((path, file));
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return Err(()),
        }
    }
    Err(())
}

fn write_and_sync(file: &mut File, bytes: &[u8]) -> Result<(), ()> {
    file.write_all(bytes).map_err(|_| ())?;
    file.sync_all().map_err(|_| ())
}

fn sync_folder(parent: &Path) -> Result<(), ()> {
    let folder = File::open(parent).map_err(|_| ())?;
    folder.sync_all().map_err(|_| ())
}
