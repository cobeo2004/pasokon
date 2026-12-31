//! Clicking a page control by selector or at a point.

use pasokon_core::CoreError;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::super::call::Call;
use super::super::errors;
use super::super::input::buttons::Button;
use super::super::viewer::{Kind, Shown};
use super::helper;
use crate::daemon::server::agent::{SpaceSpec, parse_args};

const MIN_CLICK_COUNT: u32 = 1;
const MAX_CLICK_COUNT: u32 = 3;

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ClickArgs {
    /// The tab id to click in
    #[serde(default)]
    #[schemars(length(equal = helper::TAB_ID_LEN))]
    tab_id: Option<String>,
    /// A CSS selector to click, or give x and y instead
    #[serde(default)]
    #[schemars(length(min = 1))]
    selector: Option<String>,
    /// The x coordinate in pixels
    #[serde(default)]
    x: Option<f64>,
    /// The y coordinate in pixels
    #[serde(default)]
    y: Option<f64>,
    /// The mouse button to click, default left
    #[serde(default)]
    button: Option<Button>,
    /// How many clicks, 1 to 3, default 1
    #[serde(default)]
    #[schemars(range(min = MIN_CLICK_COUNT, max = MAX_CLICK_COUNT))]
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
    let button = args.button.unwrap_or(Button::Left);
    let count = args.count.unwrap_or(1);
    if !(MIN_CLICK_COUNT..=MAX_CLICK_COUNT).contains(&count) {
        return Err(errors::invalid_input());
    }
    let request = json!({
        "tool": "click",
        "tabId": args.tab_id,
        "selector": selector,
        "x": x,
        "y": y,
        "button": button.name(),
        "count": count,
    });
    let shown = Some(Shown::only(Kind::click(button.code(), count)));
    let value = helper::change(call, space, request, shown).await?;
    let result: ClickResult =
        serde_json::from_value(value).map_err(|_| errors::desktop_failed())?;
    if !result.x.is_finite() || !result.y.is_finite() {
        return Err(errors::desktop_failed());
    }
    serde_json::to_value(result).map_err(|_| errors::desktop_failed())
}
