//! Reading the browser's tabs and the current page's controls and text.

use pasokon_core::CoreError;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::super::call::Call;
use super::super::errors;
use super::helper;
use crate::daemon::server::agent::{SpaceSpec, parse_args};

const MAX_TEXT_BYTES: usize = 32 * 1024;
const MAX_ELEMENTS: usize = 200;
const MAX_NAME_CHARS: usize = 200;
const MAX_VALUE_CHARS: usize = 1_000;
const MAX_TITLE_CHARS: usize = 500;
const MAX_URL_CHARS: usize = 8_192;

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct StateArgs {
    /// The tab id to read instead of the first tab
    #[serde(default)]
    #[schemars(length(equal = helper::TAB_ID_LEN))]
    tab_id: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TabResult {
    tab_id: String,
    title: String,
    url: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ElementResult {
    selector: String,
    role: String,
    name: String,
    value: Option<String>,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PageResult {
    tab_id: String,
    url: String,
    title: String,
    loading: bool,
    text: String,
    elements: Vec<ElementResult>,
    truncated: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StateResult {
    tabs: Vec<TabResult>,
    page: Option<PageResult>,
}

pub(crate) async fn browser_state(
    call: &Call,
    space: &SpaceSpec,
    raw: Value,
) -> Result<Value, CoreError> {
    let args: StateArgs = parse_args(raw)?;
    helper::check_tab_arg(&args.tab_id)?;
    let request = json!({"tool": "state", "tabId": args.tab_id});
    let value = helper::read(call, space, request).await?;
    let result: StateResult =
        serde_json::from_value(value).map_err(|_| errors::desktop_failed())?;
    validate(&result)?;
    serde_json::to_value(result).map_err(|_| errors::desktop_failed())
}

fn validate(result: &StateResult) -> Result<(), CoreError> {
    for tab in &result.tabs {
        if !helper::valid_tab_id(&tab.tab_id)
            || tab.title.chars().count() > MAX_TITLE_CHARS
            || tab.url.chars().count() > MAX_URL_CHARS
        {
            return Err(errors::desktop_failed());
        }
    }
    let Some(page) = &result.page else {
        return Ok(());
    };
    if !helper::valid_tab_id(&page.tab_id)
        || !result.tabs.iter().any(|tab| tab.tab_id == page.tab_id)
        || page.title.chars().count() > MAX_TITLE_CHARS
        || page.url.chars().count() > MAX_URL_CHARS
        || page.text.len() > MAX_TEXT_BYTES
        || page.elements.len() > MAX_ELEMENTS
    {
        return Err(errors::desktop_failed());
    }
    for element in &page.elements {
        let coordinates_ok = [element.x, element.y, element.width, element.height]
            .into_iter()
            .all(f64::is_finite);
        let password_ok = element.role != "password" || element.value.is_none();
        let value_ok = element
            .value
            .as_ref()
            .is_none_or(|value| value.chars().count() <= MAX_VALUE_CHARS);
        if element.selector.is_empty()
            || element.name.chars().count() > MAX_NAME_CHARS
            || !coordinates_ok
            || element.width < 0.0
            || element.height < 0.0
            || !password_ok
            || !value_ok
        {
            return Err(errors::desktop_failed());
        }
    }
    Ok(())
}
