//! Environment and home-folder checks for the private Cua home.

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

use pasokon_core::{CoreError, ErrorCode};

const RUNTIME_VARS: [&str; 4] = [
    "CUA_RUNTIME_CONTAINER",
    "CUA_RUNTIME_LINUX",
    "CUA_RUNTIME_CONTAINER_PATH",
    "CUA_RUNTIME_LINUX_PATH",
];

/// A checked private Cua home directory and its Docker ownership tag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CuaHome {
    home: PathBuf,
    tag: String,
}

impl CuaHome {
    /// Checks the home folder and process environment before any Cua call.
    ///
    /// Cua reads these variables from the process environment, so a wrong value
    /// would use the person's own Cua folder, send telemetry or turn the
    /// firewall off. We cannot set them here (`set_var` is unsafe and
    /// `unsafe_code` is forbidden); whoever starts us must.
    pub fn check(
        home: &Path,
        user_home: &Path,
        env: impl Fn(&str) -> Option<OsString>,
    ) -> Result<Self, CoreError> {
        if !home.is_absolute() {
            return Err(failed("CUA_HOME must be an absolute path."));
        }
        if home
            .components()
            .any(|component| matches!(component, Component::ParentDir))
        {
            return Err(failed("CUA_HOME must not contain '..'."));
        }
        match env("CUA_HOME") {
            Some(value) if value.as_os_str() == home.as_os_str() => {}
            _ => return Err(failed("CUA_HOME must equal the pasokon Cua home folder.")),
        }
        match env("DO_NOT_TRACK").as_deref() {
            Some(value) if value == "1" => {}
            _ => return Err(failed("DO_NOT_TRACK must be 1.")),
        }
        match env("CUA_TELEMETRY").as_deref() {
            Some(value) if value == "0" => {}
            _ => return Err(failed("CUA_TELEMETRY must be 0.")),
        }
        if env("CUA_SECURE_DEFAULT").is_some() {
            return Err(failed("CUA_SECURE_DEFAULT must be unset."));
        }
        for name in RUNTIME_VARS {
            if env(name).is_some() {
                return Err(failed(&format!("{name} must be unset.")));
            }
        }
        let resolved =
            resolve_for_check(home).map_err(|_| failed("CUA_HOME could not be resolved."))?;
        let user_cua = resolve_for_check(&user_home.join(".cua"))
            .map_err(|_| failed("CUA_HOME could not be checked against the person's folders."))?;
        let user_cua_local = resolve_for_check(&user_home.join(".cua-local"))
            .map_err(|_| failed("CUA_HOME could not be checked against the person's folders."))?;
        if resolved == user_cua
            || resolved.starts_with(&user_cua)
            || resolved == user_cua_local
            || resolved.starts_with(&user_cua_local)
        {
            return Err(failed(
                "CUA_HOME must not resolve to ~/.cua or ~/.cua-local or inside them.",
            ));
        }
        let tag = cua_vmm::container::home_tag_for(home);
        Ok(Self {
            home: home.to_path_buf(),
            tag,
        })
    }

    /// Returns the checked private Cua home path.
    pub fn home(&self) -> &Path {
        &self.home
    }

    /// Returns the Docker ownership tag for this home.
    pub fn tag(&self) -> &str {
        &self.tag
    }
}

/// Resolves symlinks and `..` for a path that may not exist yet.
pub fn resolve_for_check(path: &Path) -> std::io::Result<PathBuf> {
    if !path.is_absolute() {
        let cwd = std::env::current_dir()?;
        return resolve_for_check(&cwd.join(path));
    }
    if path.exists() {
        return std::fs::canonicalize(path);
    }
    let mut resolved = PathBuf::new();
    let mut missing = false;
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                resolved.pop();
            }
            Component::RootDir => resolved.push(Path::new("/")),
            Component::Prefix(prefix) => resolved.push(prefix.as_os_str()),
            Component::Normal(part) => {
                resolved.push(part);
                if missing {
                    continue;
                }
                match std::fs::symlink_metadata(&resolved) {
                    Ok(meta) => {
                        if meta.file_type().is_symlink() {
                            resolved = std::fs::canonicalize(&resolved)?;
                        }
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                        missing = true;
                    }
                    Err(error) => return Err(error),
                }
            }
        }
    }
    Ok(resolved)
}

fn failed(message: &str) -> CoreError {
    CoreError::new(ErrorCode::BackendFailed, message)
}
