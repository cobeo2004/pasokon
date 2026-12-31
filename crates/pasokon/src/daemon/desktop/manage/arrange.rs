//! Focusing windows and setting their frames.

use cua_spacesd_client::pb;
use pasokon_core::CoreError;
use serde::Deserialize;
use serde_json::Value;

use super::super::call::{Call, Turn};
use super::super::errors;
use super::super::look::windows;
use super::super::window_id;
use crate::daemon::server::agent::{SpaceSpec, parse_args, resolve_space};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FocusWindowArgs {
    window_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SetWindowFrameArgs {
    window_id: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

pub(crate) async fn focus_window(
    call: &Call,
    space: &SpaceSpec,
    raw: Value,
) -> Result<Value, CoreError> {
    let args: FocusWindowArgs = parse_args(raw)?;
    let reference = window_id::parse(&args.window_id)?;
    let id = resolve_space(call, space).await?;
    call.change(id, Turn::Take, move |connection| async move {
        let request = pb::ActivateWindowRequest {
            window: Some(reference),
        };
        let mut windows = connection.client().windows();
        let response = connection
            .request(connection.timeouts().request, || {
                windows.activate_window(request)
            })
            .await?
            .into_inner();
        let info = response.window.ok_or_else(errors::desktop_failed)?;
        windows::window_json(windows::from_info(&info)?)
    })
    .await
}

pub(crate) async fn set_window_frame(
    call: &Call,
    space: &SpaceSpec,
    raw: Value,
) -> Result<Value, CoreError> {
    let args: SetWindowFrameArgs = parse_args(raw)?;
    let reference = window_id::parse(&args.window_id)?;
    if ![args.x, args.y, args.width, args.height]
        .into_iter()
        .all(f64::is_finite)
    {
        return Err(errors::invalid_input());
    }
    let id = resolve_space(call, space).await?;
    call.change(id, Turn::Take, move |connection| async move {
        let request = pb::SetWindowBoundsRequest {
            window: Some(reference),
            position: Some(pb::Point {
                x: args.x,
                y: args.y,
            }),
            width: Some(args.width),
            height: Some(args.height),
        };
        let mut windows = connection.client().windows();
        let response = connection
            .request(connection.timeouts().request, || {
                windows.set_window_bounds(request)
            })
            .await?
            .into_inner();
        let info = response.window.ok_or_else(errors::desktop_failed)?;
        windows::window_json(windows::from_info(&info)?)
    })
    .await
}
