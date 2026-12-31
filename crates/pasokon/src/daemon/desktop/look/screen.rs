//! Screen size, screenshots and the desktop state summary.

use base64::Engine as _;
use cua_spacesd_client::pb;
use pasokon_core::CoreError;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::call::Call;
use super::super::connections::Connection;
use super::super::errors;
use super::windows;
use crate::daemon::server::agent::{SpaceSpec, parse_args, resolve_space};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct GetScreenSizeArgs {}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ScreenshotArgs {}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct GetDesktopStateArgs {}

pub(crate) async fn get_screen_size(
    call: &Call,
    space: &SpaceSpec,
    raw: Value,
) -> Result<Value, CoreError> {
    let _args: GetScreenSizeArgs = parse_args(raw)?;
    let id = resolve_space(call, space).await?;
    call.read(id, |connection| async move {
        let (width, height) = primary_size(&connection).await?;
        Ok(json!({"width": width, "height": height}))
    })
    .await
}

pub(crate) async fn screenshot(
    call: &Call,
    space: &SpaceSpec,
    raw: Value,
) -> Result<Value, CoreError> {
    let _args: ScreenshotArgs = parse_args(raw)?;
    let id = resolve_space(call, space).await?;
    call.read(id, |connection| async move {
        let (width, height) = primary_size(&connection).await?;
        let long = width.max(height).round();
        let max_dimension = if long.is_finite() && long >= 1.0 {
            long.min(f64::from(u32::MAX)) as u32
        } else {
            1
        };
        let request = pb::ScreenshotRequest {
            source: None,
            region: None,
            format: pb::ImageFormat::Jpeg as i32,
            quality: 80,
            max_dimension,
            include_cursor: true,
        };
        let mut computer = connection.client().computer();
        let response = connection
            .request(connection.timeouts().request, || {
                computer.screenshot(request)
            })
            .await?
            .into_inner();
        let size = response.image_size.unwrap_or_default();
        let image = base64::engine::general_purpose::STANDARD.encode(&response.image);
        Ok(json!({
            "image": image,
            "mimeType": "image/jpeg",
            "width": size.width,
            "height": size.height,
        }))
    })
    .await
}

pub(crate) async fn get_desktop_state(
    call: &Call,
    space: &SpaceSpec,
    raw: Value,
) -> Result<Value, CoreError> {
    let _args: GetDesktopStateArgs = parse_args(raw)?;
    let id = resolve_space(call, space).await?;
    call.read(id, |connection| async move {
        let (width, height) = primary_size(&connection).await?;
        let cursor = connection
            .request(connection.timeouts().request, || {
                connection.client().cursor_position()
            })
            .await?;
        let windows = windows::list_entries(&connection).await?;
        Ok(json!({
            "screen": {"width": width, "height": height},
            "cursor": {"x": cursor.0, "y": cursor.1},
            "windows": windows,
        }))
    })
    .await
}

pub(crate) async fn primary_size(connection: &Connection) -> Result<(f64, f64), CoreError> {
    let displays = connection
        .request(connection.timeouts().request, || {
            connection.client().displays()
        })
        .await?;
    let display = displays
        .iter()
        .find(|display| display.primary)
        .or_else(|| displays.first())
        .ok_or_else(errors::desktop_failed)?;
    let bounds = display.bounds.as_ref().ok_or_else(errors::desktop_failed)?;
    if !bounds.width.is_finite()
        || !bounds.height.is_finite()
        || bounds.width < 0.0
        || bounds.height < 0.0
    {
        return Err(errors::desktop_failed());
    }
    Ok((bounds.width, bounds.height))
}
