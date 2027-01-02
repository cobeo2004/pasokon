//! Fixed failure kinds and sentences for remote computers.

use cua_spacesd_client::Error as ClientError;
use pasokon_core::{CoreError, ErrorCode};

/// What is wrong with a remote computer, without any of Cua's own text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    /// The remote computer has no token yet.
    WaitingForToken,
    /// The remote computer's token is missing.
    TokenMissing,
    /// The remote computer refused the token.
    TokenRefused,
    /// The remote computer is not answering.
    NotAnswering,
    /// The remote computer has no desktop ready.
    NoDesktop,
}

impl Trouble {
    /// The fixed sentence shown for this trouble.
    pub fn text(self) -> &'static str {
        match self {
            Self::WaitingForToken => "Waiting for its token.",
            Self::TokenMissing => "Its token is missing. Remove this computer and add it again.",
            Self::TokenRefused => "The computer refused the token.",
            Self::NotAnswering => "The computer is not answering.",
            Self::NoDesktop => "The computer has no desktop ready.",
        }
    }

    /// Maps a Cua client error to a fixed trouble.
    pub fn from_cua(error: &ClientError) -> Self {
        match error {
            ClientError::Unauthenticated(_) | ClientError::PermissionDenied(_) => {
                Self::TokenRefused
            }
            ClientError::FeatureUnsupported { .. } | ClientError::DesktopNotReady(_) => {
                Self::NoDesktop
            }
            _ => Self::NotAnswering,
        }
    }

    /// Returns the fixed core error for this trouble.
    pub fn error(self) -> CoreError {
        let code = if self == Self::TokenRefused {
            ErrorCode::InvalidInput
        } else {
            ErrorCode::BackendFailed
        };
        CoreError::new(code, self.text())
    }
}
