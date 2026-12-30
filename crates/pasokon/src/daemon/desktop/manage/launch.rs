//! Launching applications and waiting briefly for their first window.

use cua_spacesd_client::{Error as ClientError, pb};
use pasokon_core::CoreError;
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::connections::Call;
use super::super::errors;
use super::super::look::windows;
use crate::daemon::server::agent::{SpaceSpec, parse_args, resolve_space};

const MAX_ARGS: usize = 32;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LaunchAppArgs {
    name: String,
    #[serde(default)]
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
    call.change(id, move |connection| async move {
        let request: pb::LaunchAppRequest = serde_json::from_value(json!({
            "app": {"name": args.name},
            "args": args.args,
            "waitForWindow": "5s",
        }))
        .map_err(|_| errors::desktop_failed())?;
        let result = connection.client().windows().launch_app(request).await;
        let response = result
            .map_err(|status| connection.fail(ClientError::from(status)))?
            .into_inner();
        let mut windows_out = Vec::with_capacity(response.windows.len());
        for info in &response.windows {
            windows_out.push(windows::from_info(info)?);
        }
        Ok(json!({"pid": response.pid, "windows": windows_out}))
    })
    .await
}
