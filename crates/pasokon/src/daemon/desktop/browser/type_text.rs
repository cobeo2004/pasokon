//! Typing into a page field, optionally clearing and submitting it.

use pasokon_core::CoreError;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::call::Call;
use super::super::errors;
use super::super::viewer::{Kind, Shown};
use super::helper;
use crate::daemon::server::agent::{SpaceSpec, parse_args};

const MAX_TEXT_CHARS: usize = 10_000;

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct TypeArgs {
    /// The tab id to type in
    #[serde(default)]
    #[schemars(length(equal = helper::TAB_ID_LEN))]
    tab_id: Option<String>,
    /// A CSS selector for the field
    #[serde(default)]
    #[schemars(length(min = 1))]
    selector: Option<String>,
    /// The text to type, at most 10000 characters
    #[schemars(length(max = MAX_TEXT_CHARS))]
    text: String,
    /// Clear the field first, default false
    #[serde(default)]
    clear: Option<bool>,
    /// Submit the form after typing, default false
    #[serde(default)]
    submit: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EmptyResult {}

pub(crate) async fn browser_type(
    call: &Call,
    space: &SpaceSpec,
    raw: Value,
) -> Result<Value, CoreError> {
    let args: TypeArgs = parse_args(raw)?;
    helper::check_tab_arg(&args.tab_id)?;
    if args.selector.as_deref() == Some("") || args.text.chars().count() > MAX_TEXT_CHARS {
        return Err(errors::invalid_input());
    }
    let request = json!({
        "tool": "type",
        "tabId": args.tab_id,
        "selector": args.selector,
        "text": args.text,
        "clear": args.clear.unwrap_or(false),
        "submit": args.submit.unwrap_or(false),
    });
    let value = helper::change(call, space, request, Some(Shown::only(Kind::Type))).await?;
    let _: EmptyResult = serde_json::from_value(value).map_err(|_| errors::desktop_failed())?;
    Ok(json!({}))
}
