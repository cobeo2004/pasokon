//! Request bodies and small response shapes for the local HTTP API.

use crate::mcp::Mode;
use pasokon_core::{CoreError, ErrorCode, Limits};
use serde::{Deserialize, Deserializer, Serialize};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WorkspaceInput {
    pub id: String,
    pub name: String,
    pub path: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CreateSpaceBody {
    pub name: String,
    #[serde(deserialize_with = "de_nullable")]
    pub workspace: Option<WorkspaceInput>,
    #[serde(default, deserialize_with = "de_nullable")]
    pub remote: Option<RemoteInput>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RemoteInput {
    pub url: String,
    pub token: String,
}
pub(crate) struct SetTokenBody {
    pub token: Option<String>,
}
impl<'de> Deserialize<'de> for SetTokenBody {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct BodyVisitor;
        impl<'de> serde::de::Visitor<'de> for BodyVisitor {
            type Value = SetTokenBody;
            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("an object with a token field")
            }
            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: serde::de::MapAccess<'de>,
            {
                let mut token: Option<String> = None;
                let mut seen = false;
                while let Some(key) = map.next_key::<String>()? {
                    if key != "token" {
                        return Err(serde::de::Error::unknown_field(&key, &["token"]));
                    }
                    if seen {
                        return Err(serde::de::Error::duplicate_field("token"));
                    }
                    seen = true;
                    token = map.next_value::<Option<String>>()?;
                }
                if !seen {
                    return Err(serde::de::Error::missing_field("token"));
                }
                Ok(SetTokenBody { token })
            }
        }
        deserializer.deserialize_map(BodyVisitor)
    }
}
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
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RunOp {
    Start,
    Resume,
    Restart,
    Suspend,
    Stop,
    Reset,
    Delete,
    Keep,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RunBody {
    pub op: RunOp,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EmptyBody {}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HandBackBody {
    pub epoch: u64,
    pub note: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct OrphanRunBody {
    pub op: String,
    #[serde(default)]
    pub name: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SyncBody {
    pub workspaces: Vec<WorkspaceInput>,
    pub complete: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RemovedBody {
    pub id: String,
}
/// Optional limit fields; a field left out keeps its default.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct SettingsInput {
    #[serde(default, deserialize_with = "de_value")]
    max_running: Option<u32>,
    #[serde(default, deserialize_with = "de_value")]
    memory_mb: Option<u64>,
    #[serde(default, deserialize_with = "de_value")]
    idle_suspend_minutes: Option<u32>,
    #[serde(default, deserialize_with = "de_value")]
    takeover_timeout_seconds: Option<u32>,
    #[serde(default, deserialize_with = "de_value")]
    human_wait_seconds: Option<u32>,
    #[serde(default, deserialize_with = "de_value")]
    max_file_bytes: Option<u64>,
    #[serde(default, deserialize_with = "de_value")]
    sync_max_bytes: Option<u64>,
    #[serde(default, deserialize_with = "de_value")]
    sync_max_files: Option<u64>,
    #[serde(default, deserialize_with = "de_value")]
    mcp_mode: Option<String>,
}
impl SettingsInput {
    pub(crate) fn to_limits(&self) -> Limits {
        let mut limits = Limits::default();
        if let Some(value) = self.max_running {
            limits.max_running = value;
        }
        if let Some(value) = self.memory_mb {
            limits.memory_mb = value;
        }
        if let Some(value) = self.idle_suspend_minutes {
            limits.idle_suspend_minutes = value;
        }
        if let Some(value) = self.takeover_timeout_seconds {
            limits.takeover_timeout_s = value;
        }
        if let Some(value) = self.human_wait_seconds {
            limits.human_wait_s = value;
        }
        if let Some(value) = self.max_file_bytes {
            limits.max_file_bytes = value;
        }
        if let Some(value) = self.sync_max_bytes {
            limits.sync_max_bytes = value;
        }
        if let Some(value) = self.sync_max_files {
            limits.sync_max_files = value;
        }
        limits
    }
    pub(crate) fn to_mcp_mode(&self) -> Result<Mode, CoreError> {
        match self.mcp_mode.as_deref() {
            None => Ok(Mode::CodeMode),
            Some(word) => match crate::daemon::process::mcp_file::parse(word) {
                Some(mode) => Ok(mode),
                None => Err(CoreError::new(
                    ErrorCode::InvalidInput,
                    "mcp_mode must be codemode or direct.",
                )),
            },
        }
    }
}
fn de_value<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}
fn de_nullable<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer)
}
#[derive(Serialize)]
pub(crate) struct Empty {}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SpaceIdValue {
    pub space_id: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SpaceIdMaybe {
    pub space_id: Option<String>,
}
#[derive(Serialize)]
pub(crate) struct SyncResponse {
    pub removed: Vec<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TakeResponse {
    pub lease: crate::daemon::server::wire::lease::LeaseWire,
    pub saved: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_error: Option<StartError>,
}
#[derive(Serialize)]
pub(crate) struct StartError {
    pub code: &'static str,
    pub message: String,
}
#[derive(Serialize)]
pub(crate) struct LeaseResponse {
    pub lease: crate::daemon::server::wire::lease::LeaseWire,
}
