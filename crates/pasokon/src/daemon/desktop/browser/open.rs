//! Opening a web page in our browser.

use pasokon_core::CoreError;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::super::call::Call;
use super::super::errors;
use super::helper;
use crate::daemon::server::agent::{SpaceSpec, parse_args};

const MAX_URL_BYTES: usize = 8_192;
const MAX_URL_CHARS: usize = 8_192;
const MAX_TITLE_CHARS: usize = 500;

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct OpenArgs {
    /// The page address
    #[schemars(length(max = MAX_URL_BYTES))]
    url: String,
    /// Open the page in a new tab, default false
    #[serde(default)]
    new_tab: Option<bool>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OpenResult {
    tab_id: String,
    url: String,
    title: String,
    loading: bool,
}

pub(crate) async fn browser_open(
    call: &Call,
    space: &SpaceSpec,
    raw: Value,
) -> Result<Value, CoreError> {
    let args: OpenArgs = parse_args(raw)?;
    validate_url(&args.url)?;
    let request = json!({
        "tool": "open",
        "url": args.url,
        "newTab": args.new_tab.unwrap_or(false),
    });
    let value = helper::change(call, space, request, None).await?;
    let result: OpenResult = serde_json::from_value(value).map_err(|_| errors::desktop_failed())?;
    if !helper::valid_tab_id(&result.tab_id)
        || result.url.chars().count() > MAX_URL_CHARS
        || result.title.chars().count() > MAX_TITLE_CHARS
    {
        return Err(errors::desktop_failed());
    }
    serde_json::to_value(result).map_err(|_| errors::desktop_failed())
}

fn validate_url(url: &str) -> Result<(), CoreError> {
    if url.len() > MAX_URL_BYTES
        || url.chars().any(char::is_control)
        || !(url == "about:blank" || url.starts_with("http://") || url.starts_with("https://"))
    {
        return Err(errors::invalid_input());
    }
    Ok(())
}
