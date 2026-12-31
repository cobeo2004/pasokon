//! Resolving which Space an explicit id, environment id or folder refers to.

use super::state::space_not_found;
use super::{SpaceId, State};
use crate::shared::{CoreError, ErrorCode};
use std::path::{Component, Path};

const NO_COMPUTER_MESSAGE: &str =
    "This workspace has no computer. A person can make one in the Pasokon panel in Orca.";

impl State {
    /// Resolves which Space an explicit id, environment id or folder refers to.
    /// Resolve links and letter case in the path first.
    /// An explicit id never falls back. A malformed environment id is an error
    /// with no fallback, but a well-formed environment id that is not saved is
    /// treated as absent and resolution goes on with the folder.
    pub fn resolve(
        &self,
        explicit: Option<&str>,
        env: Option<&str>,
        cwd: Option<&str>,
    ) -> Result<SpaceId, CoreError> {
        if let Some(value) = explicit {
            return self.resolve_id(value);
        }
        if let Some(value) = env.filter(|value| !value.is_empty()) {
            let id = SpaceId::parse(value).map_err(|_| space_not_found())?;
            if self.spaces.contains_key(&id) {
                return Ok(id);
            }
        }
        let cwd = cwd.ok_or_else(no_computer)?;
        let cwd_parts = path_parts(cwd).ok_or_else(no_computer)?;
        let mut best: Option<(SpaceId, usize)> = None;
        for (id, record) in &self.spaces {
            let Some(binding) = &record.binding else {
                continue;
            };
            let Some(bound_parts) = path_parts(&binding.path) else {
                continue;
            };
            if !cwd_parts.starts_with(&bound_parts) {
                continue;
            }
            let length = bound_parts.len();
            match best {
                Some((_, best_length)) if best_length >= length => {}
                _ => best = Some((*id, length)),
            }
        }
        best.map(|(id, _)| id).ok_or_else(no_computer)
    }

    fn resolve_id(&self, value: &str) -> Result<SpaceId, CoreError> {
        let id = SpaceId::parse(value).map_err(|_| space_not_found())?;
        if self.spaces.contains_key(&id) {
            Ok(id)
        } else {
            Err(space_not_found())
        }
    }
}

fn no_computer() -> CoreError {
    CoreError::new(ErrorCode::SpaceNotFound, NO_COMPUTER_MESSAGE)
}

#[derive(PartialEq, Eq)]
enum PathPart {
    Root,
    Prefix(String),
    Name(String),
}

fn path_parts(text: &str) -> Option<Vec<PathPart>> {
    let path = Path::new(text);
    if !path.is_absolute() {
        return None;
    }
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            Component::RootDir => parts.push(PathPart::Root),
            Component::Prefix(prefix) => {
                parts.push(PathPart::Prefix(prefix.as_os_str().to_str()?.to_string()));
            }
            Component::CurDir => {}
            Component::Normal(name) => parts.push(PathPart::Name(name.to_str()?.to_string())),
            Component::ParentDir => return None,
        }
    }
    Some(parts)
}
