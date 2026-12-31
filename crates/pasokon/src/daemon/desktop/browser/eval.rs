//! Running a script in a page and returning its JSON value or thrown error.

use pasokon_core::CoreError;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::call::Call;
use super::super::errors;
use super::helper;
use crate::daemon::server::agent::{SpaceSpec, parse_args};

const MAX_SCRIPT_CHARS: usize = 32_768;
const MAX_VALUE_BYTES: usize = 64 * 1024;
const MAX_ERROR_CHARS: usize = 500;

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct EvalArgs {
    /// The tab id to run in
    #[serde(default)]
    #[schemars(length(equal = helper::TAB_ID_LEN))]
    tab_id: Option<String>,
    /// The script to run, at most 32768 characters
    #[schemars(length(max = MAX_SCRIPT_CHARS))]
    script: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ValueResult {
    value: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ErrorResult {
    error: String,
}

pub(crate) async fn browser_eval(
    call: &Call,
    space: &SpaceSpec,
    raw: Value,
) -> Result<Value, CoreError> {
    let args: EvalArgs = parse_args(raw)?;
    helper::check_tab_arg(&args.tab_id)?;
    if args.script.chars().count() > MAX_SCRIPT_CHARS {
        return Err(errors::invalid_input());
    }
    let request = json!({
        "tool": "eval",
        "tabId": args.tab_id,
        "script": args.script,
    });
    let value = helper::change(call, space, request, None).await?;
    if let Ok(value_result) = serde_json::from_value::<ValueResult>(value.clone()) {
        let bytes =
            serde_json::to_vec(&value_result.value).map_err(|_| errors::desktop_failed())?;
        if bytes.len() > MAX_VALUE_BYTES {
            return Err(helper::value_too_large());
        }
        return Ok(json!({"value": value_result.value}));
    }
    if let Ok(error_result) = serde_json::from_value::<ErrorResult>(value)
        && error_result.error.chars().count() <= MAX_ERROR_CHARS
    {
        return Ok(json!({"error": error_result.error}));
    }
    Err(errors::desktop_failed())
}
