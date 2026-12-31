//! Whether a person may still press, and why not.

use pasokon_core::CoreError;

/// Why a person's event was not sent.
pub(crate) enum Refused {
    ViewerGone,
    Core(CoreError),
}

impl From<CoreError> for Refused {
    fn from(error: CoreError) -> Self {
        Self::Core(error)
    }
}

/// Says whether the person may still press; asked again after every wait.
pub(crate) type Allowed<'a> = &'a (dyn Fn() -> Result<(), Refused> + Send + Sync);
