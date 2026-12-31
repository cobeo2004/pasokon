//! Clicking a page control by selector or at a point.

use pasokon_core::CoreError;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::super::call::Call;
use super::super::errors;
use super::helper;
use crate::daemon::server::agent::{SpaceSpec, parse_args};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ClickArgs {
    #[serde(default)]
    tab_id: Option<String>,
    #[serde(default)]
    selector: Option<String>,
    #[serde(default)]
    x: Option<f64>,
    #[serde(default)]
    y: Option<f64>,
    #[serde(default)]
    button: Option<String>,
    #[serde(default)]
    count: Option<u32>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ClickResult {
    x: f64,
    y: f64,
}

pub(crate) async fn browser_click(
    call: &Call,
    space: &SpaceSpec,
    raw: Value,
) -> Result<Value, CoreError> {
    let args: ClickArgs = parse_args(raw)?;
    helper::check_tab_arg(&args.tab_id)?;
    let (selector, x, y) = match (args.selector, args.x, args.y) {
        (Some(selector), None, None) => {
            if selector.is_empty() {
                return Err(errors::invalid_input());
            }
            (Some(selector), None, None)
        }
        (None, Some(x), Some(y)) if x.is_finite() && y.is_finite() => (None, Some(x), Some(y)),
        _ => return Err(errors::invalid_input()),
    };
    let button = match args.button.as_deref().unwrap_or("left") {
        "left" => "left",
        "right" => "right",
        "middle" => "middle",
        _ => return Err(errors::invalid_input()),
    };
    let count = args.count.unwrap_or(1);
    if !(1..=3).contains(&count) {
        return Err(errors::invalid_input());
    }
    let request = json!({
        "tool": "click",
        "tabId": args.tab_id,
        "selector": selector,
        "x": x,
        "y": y,
        "button": button,
        "count": count,
    });
    let value = helper::change(call, space, request).await?;
    let result: ClickResult =
        serde_json::from_value(value).map_err(|_| errors::desktop_failed())?;
    if !result.x.is_finite() || !result.y.is_finite() {
        return Err(errors::desktop_failed());
    }
    serde_json::to_value(result).map_err(|_| errors::desktop_failed())
}
