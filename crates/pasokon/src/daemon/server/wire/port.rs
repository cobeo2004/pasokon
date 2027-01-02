//! Request body for the Mac port route.

use serde::{Deserialize, Deserializer};

pub(crate) struct PortBody {
    pub port: Option<u16>,
}

impl<'de> Deserialize<'de> for PortBody {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = serde_json::Value::deserialize(deserializer)?;
        let object = value
            .as_object()
            .ok_or_else(|| serde::de::Error::custom("port body"))?;
        if object.len() != 1 || !object.contains_key("port") {
            return Err(serde::de::Error::custom("port body"));
        }
        let port = match object.get("port") {
            Some(serde_json::Value::Null) => None,
            Some(serde_json::Value::Number(number)) => match number.as_u64() {
                Some(raw) if raw <= u16::MAX as u64 => Some(raw as u16),
                _ => return Err(serde::de::Error::custom("port")),
            },
            _ => return Err(serde::de::Error::custom("port")),
        };
        Ok(PortBody { port })
    }
}
