//! The private data folder and its `cua/` home.

use std::path::{Path, PathBuf};

use pasokon_core::{CoreError, ErrorCode};

/// Resolves the data folder from the flag or the default under `$HOME`.
pub fn resolve_data_dir(given: Option<PathBuf>) -> Result<PathBuf, CoreError> {
    let absolute = match given {
        Some(path) => {
            if path.is_absolute() {
                path
            } else {
                let cwd = std::env::current_dir().map_err(|_| folder_error())?;
                cwd.join(path)
            }
        }
        None => {
            let home = user_home()?;
            home.join("Library")
                .join("Application Support")
                .join("pasokon")
        }
    };
    rebuild(absolute)
}

fn rebuild(path: PathBuf) -> Result<PathBuf, CoreError> {
    use std::path::Component;
    let mut rebuilt = PathBuf::new();
    for component in path.components() {
        match component {
            Component::ParentDir => return Err(folder_error()),
            Component::CurDir => {}
            Component::RootDir | Component::Prefix(_) | Component::Normal(_) => {
                rebuilt.push(component.as_os_str());
            }
        }
    }
    if !rebuilt.is_absolute() {
        return Err(folder_error());
    }
    Ok(rebuilt)
}

/// Returns the person's home folder from the environment.
pub fn user_home() -> Result<PathBuf, CoreError> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(folder_error)?;
    if !home.is_absolute() {
        return Err(folder_error());
    }
    Ok(home)
}

/// Creates the data folder and `cua/` as private 0700 folders.
pub fn ensure_dirs(data_dir: &Path) -> Result<(), CoreError> {
    ensure_private_dir(data_dir)?;
    ensure_private_dir(&data_dir.join("cua"))
}

fn ensure_private_dir(path: &Path) -> Result<(), CoreError> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() || !metadata.is_dir() {
                return Err(folder_error());
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let mut builder = std::fs::DirBuilder::new();
            builder.recursive(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            builder.create(path).map_err(|_| folder_error())?;
            let metadata = std::fs::symlink_metadata(path).map_err(|_| folder_error())?;
            if metadata.file_type().is_symlink() || !metadata.is_dir() {
                return Err(folder_error());
            }
        }
        Err(_) => return Err(folder_error()),
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let permissions = std::fs::Permissions::from_mode(0o700);
        std::fs::set_permissions(path, permissions).map_err(|_| folder_error())?;
    }
    Ok(())
}

fn folder_error() -> CoreError {
    CoreError::new(
        ErrorCode::BackendFailed,
        "The data folder could not be used.",
    )
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use pasokon_core::ErrorCode;

    use super::resolve_data_dir;

    #[test]
    fn resolve_data_dir_refuses_parent_dir() {
        let refused = match resolve_data_dir(Some(PathBuf::from("/tmp/pasokon/../data"))) {
            Ok(_) => false,
            Err(error) => error.code == ErrorCode::BackendFailed,
        };
        assert!(refused);
    }
}
