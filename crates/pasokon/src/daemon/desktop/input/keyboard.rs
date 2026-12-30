//! Keyboard tools built from tracked key steps.

use cua_spacesd_client::KeySpec;
use cua_spacesd_client::pb;
use cua_spacesd_client::pb::keyboard_request::Action as KeyboardAction;
use pasokon_core::CoreError;
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::connections::Call;
use super::super::errors;
use super::hands::{Input, named};
use super::pointer::modifiers;
use crate::daemon::server::agent::{SpaceSpec, parse_args, resolve_space};

const MAX_TEXT_CHARS: usize = 10_000;
const TEXT_CHUNK_CHARS: usize = 40;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TypeTextArgs {
    text: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PressKeyArgs {
    key: String,
    #[serde(default)]
    modifiers: Option<Vec<String>>,
    #[serde(default)]
    repeat: Option<u32>,
}

pub(crate) async fn type_text(
    call: &Call,
    space: &SpaceSpec,
    raw: Value,
) -> Result<Value, CoreError> {
    let args: TypeTextArgs = parse_args(raw)?;
    let length = args.text.chars().count();
    if length == 0 || length > MAX_TEXT_CHARS {
        return Err(errors::invalid_input());
    }
    let id = resolve_space(call, space).await?;
    let chars: Vec<char> = args.text.chars().collect();
    let chunks: Vec<String> = chars
        .chunks(TEXT_CHUNK_CHARS)
        .map(|chunk| chunk.iter().collect())
        .collect();
    call.input(id, move |hands| async move {
        for chunk in chunks {
            let action = KeyboardAction::Type(pb::KeyboardType {
                text: chunk,
                mode: pb::TextEntryMode::Keystrokes as i32,
                delay: None,
            });
            hands.step(Input::Keyboard(action)).await?;
        }
        Ok(json!({}))
    })
    .await
}

pub(crate) async fn press_key(
    call: &Call,
    space: &SpaceSpec,
    raw: Value,
) -> Result<Value, CoreError> {
    let args: PressKeyArgs = parse_args(raw)?;
    let spec = KeySpec::parse(&args.key).map_err(|_| errors::invalid_input())?;
    let key_input = spec.to_pb();
    let repeat = args.repeat.unwrap_or(1);
    if !(1..=50).contains(&repeat) {
        return Err(errors::invalid_input());
    }
    let keys = modifiers(args.modifiers.as_ref())?;
    let id = resolve_space(call, space).await?;
    call.input(id, move |hands| async move {
        for _ in 0..repeat {
            let action = if keys.is_empty() {
                KeyboardAction::Press(pb::KeyboardPress {
                    key: Some(key_input.clone()),
                    modifiers: Vec::new(),
                    repeat: 1,
                })
            } else {
                let mut chord: Vec<pb::KeyInput> = keys.iter().map(|code| named(*code)).collect();
                chord.push(key_input.clone());
                KeyboardAction::Hotkey(pb::KeyboardHotkey { keys: chord })
            };
            hands.step(Input::Keyboard(action)).await?;
        }
        Ok(json!({}))
    })
    .await
}
