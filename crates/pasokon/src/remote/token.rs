//! Remote computer tokens.

use std::fmt;

use pasokon_core::{CoreError, ErrorCode, Private};

/// A remote computer's access token, hidden from debug output and never saved.
#[derive(Clone, PartialEq, Eq)]
pub struct RemoteToken(Private);

impl RemoteToken {
    /// Parses a trimmed token of 1 to 4096 visible ASCII characters.
    pub fn parse(input: &str) -> Result<Self, CoreError> {
        let trimmed = input.trim();
        let length = trimmed.chars().count();
        let valid = (1..=4096).contains(&length)
            && trimmed.bytes().all(|byte| (0x21..=0x7e).contains(&byte));
        if !valid {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                "The token is not valid.",
            ));
        }
        Ok(Self(Private::new(trimmed)))
    }

    /// Returns the token text.
    pub fn expose(&self) -> &str {
        self.0.expose()
    }
}

impl fmt::Debug for RemoteToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RemoteToken")
    }
}
