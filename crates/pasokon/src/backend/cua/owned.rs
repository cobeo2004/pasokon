//! Ownership checks and power mapping over plain container data.

use std::collections::HashMap;

use pasokon_core::{CoreError, ErrorCode, Power};

/// A plain container row used by ownership and power checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerRow {
    /// The full Docker container id.
    pub id: String,
    /// The container name as Docker reports it, possibly with a leading slash.
    pub name: String,
    /// The container labels.
    pub labels: HashMap<String, String>,
    /// The Docker state name, such as `running` or `paused`.
    pub state: String,
    /// When the container was created, in milliseconds since 1970.
    pub created_at: Option<u64>,
}

/// A full Docker container id.
pub type FullId = String;

/// Returns whether a container carries our home tag and the sandbox kind.
pub fn is_ours(labels: &HashMap<String, String>, home_tag: &str) -> bool {
    let home_matches = labels
        .get(cua_vmm::container::LABEL_HOME)
        .is_some_and(|value| value == home_tag);
    let kind_matches = labels
        .get(cua_vmm::container::LABEL_KIND)
        .is_some_and(|value| value == "sandbox");
    home_matches && kind_matches
}

/// Maps a Docker state name to a Space power state, or `None` when it is left out.
pub fn map_power(state: &str) -> Option<Power> {
    match state {
        "running" | "restarting" => Some(Power::Running),
        "paused" => Some(Power::Paused),
        "created" | "exited" | "dead" => Some(Power::Stopped),
        _ => None,
    }
}

/// Removes Docker's leading slash from a container name.
pub fn normalize_name(name: &str) -> &str {
    match name.strip_prefix('/') {
        Some(stripped) => stripped,
        None => name,
    }
}

/// Finds the one container that is ours with this exact name.
///
/// None is `space_not_found`; more than one is `backend_failed`. An unknown or
/// removing state is `backend_failed` because the Space was named directly.
pub fn find_one(rows: &[ContainerRow], name: &str, home_tag: &str) -> Result<FullId, CoreError> {
    let mut found: Option<&ContainerRow> = None;
    let mut count = 0usize;
    for row in rows {
        if normalize_name(&row.name) == name && is_ours(&row.labels, home_tag) {
            count += 1;
            if found.is_none() {
                found = Some(row);
            }
        }
    }
    if count == 0 {
        return Err(CoreError::new(ErrorCode::SpaceNotFound, "Space not found."));
    }
    if count > 1 {
        return Err(CoreError::new(
            ErrorCode::BackendFailed,
            "More than one container has this name.",
        ));
    }
    let row = match found {
        Some(row) => row,
        None => {
            return Err(CoreError::new(ErrorCode::SpaceNotFound, "Space not found."));
        }
    };
    if map_power(&row.state).is_none() {
        return Err(CoreError::new(
            ErrorCode::BackendFailed,
            "The desktop is in an unknown state.",
        ));
    }
    Ok(row.id.clone())
}
