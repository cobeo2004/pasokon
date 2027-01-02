//! Choosing whose workspace a person's project route runs on.

use pasokon_core::{Binding, CoreError, ErrorCode, SpaceId};

use super::project_types::NO_WORKSPACE_MESSAGE;
use super::state::Hub;
use super::types::{daemon_not_running_error, space_not_found_error};

/// Which project route is resolving a workspace.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PersonWorkspaceNeed {
    /// Sync takes any workspace on a standalone computer.
    Sync,
    /// Setup takes the synced workspace, or any when nothing was synced.
    Setup,
    /// Start takes the computer's workspace or its synced one.
    Start,
}

impl Hub {
    /// Applies the person's workspace rules and returns the binding to run on.
    pub(crate) fn resolve_person_workspace(
        &self,
        id: SpaceId,
        need: PersonWorkspaceNeed,
        input: Option<Binding>,
    ) -> Result<Binding, CoreError> {
        let inner = self.lock();
        if inner.closing {
            return Err(daemon_not_running_error());
        }
        let record = inner
            .state
            .spaces
            .get(&id)
            .ok_or_else(space_not_found_error)?;
        match need {
            PersonWorkspaceNeed::Sync => match &record.binding {
                Some(binding) => check_same(binding, input.as_ref(), binding.clone()),
                None => input.ok_or_else(invalid_request),
            },
            PersonWorkspaceNeed::Setup => match &record.binding {
                Some(binding) => check_same(binding, input.as_ref(), binding.clone()),
                None => match &record.synced {
                    Some(synced) => {
                        let input = input.ok_or_else(invalid_request)?;
                        if input.workspace_id == synced.workspace.workspace_id {
                            Ok(synced.workspace.clone())
                        } else {
                            Err(CoreError::new(
                                ErrorCode::SyncFailed,
                                "This computer holds another project. Press Sync to replace it.",
                            ))
                        }
                    }
                    None => input.ok_or_else(invalid_request),
                },
            },
            PersonWorkspaceNeed::Start => match &record.binding {
                Some(binding) => Ok(binding.clone()),
                None => match &record.synced {
                    Some(synced) => Ok(synced.workspace.clone()),
                    None => Err(CoreError::new(
                        ErrorCode::PathNotAllowed,
                        NO_WORKSPACE_MESSAGE,
                    )),
                },
            },
        }
    }
}

fn check_same(
    binding: &Binding,
    input: Option<&Binding>,
    use_binding: Binding,
) -> Result<Binding, CoreError> {
    let Some(input) = input else {
        return Err(invalid_request());
    };
    if input.workspace_id == binding.workspace_id {
        Ok(use_binding)
    } else {
        Err(CoreError::new(
            ErrorCode::InvalidInput,
            "This computer belongs to another workspace.",
        ))
    }
}

fn invalid_request() -> CoreError {
    CoreError::new(ErrorCode::InvalidInput, "The request is not valid.")
}
