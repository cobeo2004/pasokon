//! Listing installed and running applications through the driver.

use pasokon_core::CoreError;
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;
use serde_json::{Value, json};

use super::super::call::Call;
use super::super::connections::Connection;
use super::super::driver;
use super::super::errors;
use crate::daemon::server::agent::{SpaceSpec, parse_args, resolve_space};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ListAppsArgs {}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AppEntry {
    name: String,
    running: bool,
    launch_path: Option<String>,
}

pub(crate) async fn list_apps(
    call: &Call,
    space: &SpaceSpec,
    raw: Value,
) -> Result<Value, CoreError> {
    let _args: ListAppsArgs = parse_args(raw)?;
    let id = resolve_space(call, space).await?;
    let apps = call
        .read(id, |connection| async move { list(&connection).await })
        .await?;
    serde_json::to_value(apps).map_err(|_| errors::desktop_failed())
}

async fn list(connection: &Connection) -> Result<Vec<AppEntry>, CoreError> {
    let result = driver::call(connection, "list_apps", json!({})).await?;
    let items = result
        .get("apps")
        .and_then(Value::as_array)
        .ok_or_else(errors::desktop_failed)?;
    let mut apps = Vec::with_capacity(items.len());
    for item in items {
        let name = item
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(errors::desktop_failed)?
            .to_string();
        let running = item
            .get("running")
            .and_then(Value::as_bool)
            .ok_or_else(errors::desktop_failed)?;
        let launch_path = match item.get("launch_path") {
            Some(Value::String(path)) => Some(path.clone()),
            Some(Value::Null) | None => None,
            _ => return Err(errors::desktop_failed()),
        };
        apps.push(AppEntry {
            name,
            running,
            launch_path,
        });
    }
    Ok(apps)
}
