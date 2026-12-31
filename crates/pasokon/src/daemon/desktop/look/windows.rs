//! Listing windows in the Cua protocol shape.

use cua_spacesd_client::pb;
use pasokon_core::CoreError;
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;

use super::super::call::Call;
use super::super::connections::Connection;
use super::super::errors;
use super::super::window_id;
use crate::daemon::server::agent::{SpaceSpec, parse_args, resolve_space};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ListWindowsArgs {}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WindowEntry {
    pub(crate) window_id: String,
    pub(crate) title: String,
    pub(crate) app: String,
    pub(crate) pid: u32,
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) width: f64,
    pub(crate) height: f64,
    pub(crate) focused: bool,
    pub(crate) state: &'static str,
}

pub(crate) async fn list_windows(
    call: &Call,
    space: &SpaceSpec,
    raw: Value,
) -> Result<Value, CoreError> {
    let _args: ListWindowsArgs = parse_args(raw)?;
    let id = resolve_space(call, space).await?;
    let entries = call
        .read(
            id,
            |connection| async move { list_entries(&connection).await },
        )
        .await?;
    serde_json::to_value(entries).map_err(|_| errors::desktop_failed())
}

pub(crate) async fn list_entries(connection: &Connection) -> Result<Vec<WindowEntry>, CoreError> {
    let request = pb::ListWindowsRequest { filter: None };
    let mut windows = connection.client().windows();
    let response = connection
        .request(connection.timeouts().request, || {
            windows.list_windows(request)
        })
        .await?
        .into_inner();
    response.windows.iter().map(from_info).collect()
}

pub(crate) async fn activate(
    connection: &Connection,
    reference: pb::WindowRef,
) -> Result<WindowEntry, CoreError> {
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
    from_info(&info)
}

pub(crate) fn from_info(info: &pb::WindowInfo) -> Result<WindowEntry, CoreError> {
    let reference = info.r#ref.as_ref().ok_or_else(errors::desktop_failed)?;
    let bounds = info.bounds.as_ref();
    let app = info.app.as_ref();
    let state = match pb::WindowState::try_from(info.state) {
        Ok(pb::WindowState::Normal) => "normal",
        Ok(pb::WindowState::Minimized) => "minimized",
        Ok(pb::WindowState::Maximized) => "maximized",
        Ok(pb::WindowState::Fullscreen) => "fullscreen",
        Ok(pb::WindowState::Hidden) => "hidden",
        _ => "unspecified",
    };
    Ok(WindowEntry {
        window_id: window_id::make(reference),
        title: info.title.clone(),
        app: app.map(|value| value.name.clone()).unwrap_or_default(),
        pid: app.map(|value| value.pid).unwrap_or_default(),
        x: bounds.map(|value| value.x).unwrap_or_default(),
        y: bounds.map(|value| value.y).unwrap_or_default(),
        width: bounds.map(|value| value.width).unwrap_or_default(),
        height: bounds.map(|value| value.height).unwrap_or_default(),
        focused: info.focused,
        state,
    })
}

pub(crate) fn window_json(entry: WindowEntry) -> Result<Value, CoreError> {
    serde_json::to_value(entry).map_err(|_| errors::desktop_failed())
}
