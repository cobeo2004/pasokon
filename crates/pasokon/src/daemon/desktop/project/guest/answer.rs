//! Strict parsing of the guest program's answer envelope.

use pasokon_core::CoreError;
use serde::Deserialize;
use serde_json::Value;

use super::errors;

pub(crate) fn parse_envelope(answer: Value, person: bool) -> Result<Value, CoreError> {
    if let Ok(ok) = serde_json::from_value::<OkAnswer>(answer.clone())
        && ok.ok
    {
        return Ok(ok.result);
    }
    if let Ok(err) = serde_json::from_value::<ErrAnswer>(answer)
        && !err.ok
    {
        return Err(match err.error.as_str() {
            "no_folder" => errors::no_folder(),
            "not_ours" => errors::not_ours(),
            "busy" => errors::busy(),
            "damaged" => errors::damaged(),
            "disk_full" => errors::computer_disk_full(),
            "other_project" => errors::other_project(person),
            _ => errors::desktop_failed(),
        });
    }
    Err(errors::desktop_failed())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OkAnswer {
    ok: bool,
    result: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ErrAnswer {
    ok: bool,
    error: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NeedAnswer {
    pub(crate) need: Vec<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HoldsAnswer {
    pub(crate) holds: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CommitAnswer {
    pub(crate) changed: u64,
    pub(crate) removed: u64,
}
