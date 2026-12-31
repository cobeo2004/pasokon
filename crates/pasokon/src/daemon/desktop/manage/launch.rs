//! Launching applications and waiting briefly for their first window.

use cua_spacesd_client::pb;
use pasokon_core::CoreError;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::call::{Call, Turn};
use super::super::errors;
use super::super::look::windows;
use crate::daemon::server::agent::{SpaceSpec, parse_args, resolve_space};

const MAX_ARGS: usize = 32;

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct LaunchAppArgs {
    /// The application name
    name: String,
    /// Arguments passed to the application after --, at most 32, default empty
    #[serde(default)]
    #[schemars(length(max = MAX_ARGS))]
    args: Vec<String>,
}

pub(crate) async fn launch_app(
    call: &Call,
    space: &SpaceSpec,
    raw: Value,
) -> Result<Value, CoreError> {
    let args: LaunchAppArgs = parse_args(raw)?;
    if args.args.len() > MAX_ARGS {
        return Err(errors::invalid_input());
    }
    let id = resolve_space(call, space).await?;
    call.change(id, Turn::Take, move |connection| async move {
        let request: pb::LaunchAppRequest = serde_json::from_value(json!({
            "app": {"name": args.name},
            "args": args.args,
            "waitForWindow": "5s",
        }))
        .map_err(|_| errors::desktop_failed())?;
        let mut windows_client = connection.client().windows();
        let response = connection
            .request(connection.timeouts().launch, || {
                windows_client.launch_app(request)
            })
            .await?
            .into_inner();
        let mut windows_out = Vec::with_capacity(response.windows.len());
        for info in &response.windows {
            windows_out.push(windows::from_info(info)?);
        }
        Ok(json!({"pid": response.pid, "windows": windows_out}))
    })
    .await
}
