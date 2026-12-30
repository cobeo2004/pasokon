//! Environment and home-folder checks for the private Cua home.

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

use pasokon_core::{CoreError, ErrorCode};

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
        let resolved = resolve_for_check(home)
            .map_err(|_| failed("The Cua home folder could not be resolved."))?;
        let user_cua = resolve_for_check(&user_home.join(".cua"))
            .map_err(|_| failed("The person's Cua folder could not be resolved."))?;
        if resolved == user_cua || resolved.starts_with(&user_cua) {
            return Err(failed("CUA_HOME must not resolve to ~/.cua or inside it."));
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
    if path.exists() {
        return std::fs::canonicalize(path);
    }
    let components: Vec<Component<'_>> = path.components().collect();
    let mut existing = components.len();
    let canonical = loop {
        let mut candidate = PathBuf::new();
        for component in components.iter().take(existing) {
            candidate.push(component.as_os_str());
        }
        if candidate.exists() {
            break std::fs::canonicalize(candidate)?;
        }
        if existing == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "no existing ancestor",
            ));
        }
        existing -= 1;
    };
    let mut out = canonical;
    for component in components.iter().skip(existing) {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::RootDir => out.push(Path::new("/")),
            Component::Prefix(prefix) => out.push(prefix.as_os_str()),
            Component::Normal(part) => out.push(part),
        }
    }
    Ok(out)
}

fn failed(message: &str) -> CoreError {
    CoreError::new(ErrorCode::BackendFailed, message)
}
