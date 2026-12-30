//! Space identifiers and their exact text and container-name forms.

use crate::shared::{CoreError, ErrorCode};
use serde::{Deserialize, Serialize};
use std::fmt;

/// A Space identifier made of 16 lowercase hex characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SpaceId([u8; 8]);

impl SpaceId {
    /// Builds an id from eight bytes, formatted as lowercase hex.
    pub fn from_bytes(bytes: [u8; 8]) -> Self {
        Self(bytes)
    }

    /// Parses exactly 16 lowercase hex characters into an id.
    pub fn parse(text: &str) -> Result<Self, CoreError> {
        if text.len() != 16 {
            return Err(invalid_id());
        }
        let mut value = 0u64;
        for byte in text.bytes() {
            let digit = match byte {
                b'0'..=b'9' => byte - b'0',
                b'a'..=b'f' => byte - b'a' + 10,
                _ => return Err(invalid_id()),
            };
            value = (value << 4) | u64::from(digit);
        }
        Ok(Self(value.to_be_bytes()))
    }

    /// Returns the Docker container name for this Space.
    pub fn container_name(&self) -> String {
        format!("pasokon-{self}")
    }

    /// Parses a Docker container name, accepting only the exact pasokon shape.
    pub fn from_container_name(name: &str) -> Option<Self> {
        let text = name.strip_prefix("pasokon-")?;
        Self::parse(text).ok()
    }
}

fn invalid_id() -> CoreError {
    CoreError::new(
        ErrorCode::InvalidInput,
        "Space id must be 16 lowercase hex characters.",
    )
}

impl fmt::Display for SpaceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for byte in self.0 {
            write!(f, "{byte:02x}")?;
        }
        Ok(())
    }
}

impl Serialize for SpaceId {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for SpaceId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).map_err(<D::Error as serde::de::Error>::custom)
    }
}
