//! Reading a window's accessibility tree through the driver.

use cua_spacesd_client::pb;
use pasokon_core::CoreError;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::call::Call;
use super::super::connections::Connection;
use super::super::driver;
use super::super::errors;
use super::super::window_id;
use super::windows::{self, WindowEntry};
use crate::daemon::server::agent::{SpaceSpec, parse_args, resolve_space};

const MAX_TREE_BYTES: usize = 200 * 1024;

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct GetAccessibilityTreeArgs {
    /// The window id from list_windows, such as 1:w1
    window_id: String,
}

pub(crate) async fn get_accessibility_tree(
    call: &Call,
    space: &SpaceSpec,
    raw: Value,
) -> Result<Value, CoreError> {
    let args: GetAccessibilityTreeArgs = parse_args(raw)?;
    let reference = window_id::parse(&args.window_id)?;
    let id = resolve_space(call, space).await?;
    call.read(id, |connection| async move {
        read_tree(&connection, reference).await
    })
    .await
}

async fn read_tree(connection: &Connection, reference: pb::WindowRef) -> Result<Value, CoreError> {
    let entries = windows::list_entries(connection).await?;
    let target = window_id::make(&reference);
    let window = entries
        .into_iter()
        .find(|entry| entry.window_id == target)
        .ok_or_else(errors::window_missing)?;
    let listed = driver::call(connection, "list_windows", json!({"pid": window.pid})).await?;
    let items = listed
        .get("windows")
        .and_then(Value::as_array)
        .ok_or_else(errors::desktop_failed)?;
    let chosen = choose(items, &reference, &window)?;
    let driver_id = chosen
        .get("window_id")
        .cloned()
        .ok_or_else(errors::desktop_failed)?;
    let state = driver::call(
        connection,
        "get_window_state",
        json!({
            "pid": window.pid,
            "window_id": driver_id,
            "include_screenshot": false,
            "include_accessibility_tree": true,
            "max_elements": 500,
        }),
    )
    .await?;
    let tree = state
        .get("tree_markdown")
        .and_then(Value::as_str)
        .ok_or_else(errors::desktop_failed)?;
    let element_count = state
        .get("element_count")
        .and_then(Value::as_u64)
        .ok_or_else(errors::desktop_failed)?;
    let already = state
        .get("truncated")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let (tree, cut) = cut_tree(tree);
    Ok(json!({
        "tree": tree,
        "elementCount": element_count,
        "truncated": already || cut,
    }))
}

fn choose<'a>(
    items: &'a [Value],
    reference: &pb::WindowRef,
    window: &WindowEntry,
) -> Result<&'a Value, CoreError> {
    let same: Vec<&Value> = items
        .iter()
        .filter(|item| {
            item.get("window_id")
                .is_some_and(|id| same_number(&reference.id, id))
        })
        .collect();
    match same.as_slice() {
        [one] => return Ok(*one),
        [] => {}
        _ => return Err(errors::window_missing()),
    }
    let fallback: Vec<&Value> = items
        .iter()
        .filter(|item| matches_title_and_frame(item, window))
        .collect();
    match fallback.as_slice() {
        [one] => Ok(*one),
        _ => Err(errors::window_missing()),
    }
}

fn same_number(reference_id: &str, value: &Value) -> bool {
    let text = match value {
        Value::String(text) => text.as_str(),
        Value::Number(number) => return number_matches(reference_id, &number.to_string()),
        _ => return false,
    };
    text == reference_id || number_matches(reference_id, text)
}

fn number_matches(reference_id: &str, text: &str) -> bool {
    match (reference_id.parse::<u64>(), text.parse::<u64>()) {
        (Ok(left), Ok(right)) => left == right,
        _ => false,
    }
}

fn matches_title_and_frame(item: &Value, window: &WindowEntry) -> bool {
    let title_matches = item.get("title").and_then(Value::as_str) == Some(window.title.as_str());
    if !title_matches {
        return false;
    }
    let Some(Value::Object(bounds)) = item.get("bounds") else {
        return false;
    };
    let field = |name: &str| bounds.get(name).and_then(Value::as_f64);
    field("x") == Some(window.x)
        && field("y") == Some(window.y)
        && field("width") == Some(window.width)
        && field("height") == Some(window.height)
}

fn cut_tree(text: &str) -> (String, bool) {
    if text.len() <= MAX_TREE_BYTES {
        return (text.to_string(), false);
    }
    let mut end = MAX_TREE_BYTES;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    (text[..end].to_string(), true)
}
