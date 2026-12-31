//! Typing into a page field, optionally clearing and submitting it.

use pasokon_core::CoreError;
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::call::Call;
use super::super::errors;
use super::helper;
use crate::daemon::server::agent::{SpaceSpec, parse_args};

const MAX_TEXT_CHARS: usize = 10_000;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TypeArgs {
    #[serde(default)]
    tab_id: Option<String>,
    #[serde(default)]
    selector: Option<String>,
    text: String,
    #[serde(default)]
    clear: Option<bool>,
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
    let value = helper::change(call, space, request).await?;
    let _: EmptyResult = serde_json::from_value(value).map_err(|_| errors::desktop_failed())?;
    Ok(json!({}))
}
