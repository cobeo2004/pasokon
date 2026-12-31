//! Launching applications and waiting briefly for their first window.

use std::collections::BTreeSet;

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
        let known: BTreeSet<String> = windows::list_entries(&connection)
            .await?
            .into_iter()
            .map(|entry| entry.window_id)
            .collect();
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
        if let Some(index) = choose_focus(&windows_out, &known) {
            let target_focused = windows_out.get(index).is_some_and(|entry| entry.focused);
            if target_focused {
                focus_only(&mut windows_out, index);
            } else if let Some(reference) = response
                .windows
                .get(index)
                .and_then(|info| info.r#ref.clone())
                && let Ok(activated) = windows::activate(&connection, reference).await
            {
                if let Some(slot) = windows_out.get_mut(index) {
                    *slot = activated;
                }
                focus_only(&mut windows_out, index);
            }
        }
        Ok(json!({"pid": response.pid, "windows": windows_out}))
    })
    .await
}

fn choose_focus(entries: &[windows::WindowEntry], known: &BTreeSet<String>) -> Option<usize> {
    let usable = |entry: &windows::WindowEntry| !matches!(entry.state, "minimized" | "hidden");
    if let Some(index) = entries
        .iter()
        .position(|entry| !known.contains(&entry.window_id) && usable(entry))
    {
        return Some(index);
    }
    if entries.iter().any(|entry| entry.focused) {
        return None;
    }
    entries.iter().position(usable)
}

fn focus_only(entries: &mut [windows::WindowEntry], target: usize) {
    for (index, entry) in entries.iter_mut().enumerate() {
        if index != target {
            entry.focused = false;
        }
    }
}
