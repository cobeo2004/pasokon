//! Keyboard tools built from tracked key steps.

use std::time::Duration;

use cua_spacesd_client::KeySpec;
use cua_spacesd_client::pb;
use cua_spacesd_client::pb::keyboard_request::Action as KeyboardAction;
use pasokon_core::CoreError;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::time::Instant;

use super::super::call::Call;
use super::super::errors;
use super::super::viewer::{Kind, Shown};
use super::actions::{Input, named};
use super::buttons::{Modifier, modifiers};
use crate::daemon::server::agent::{SpaceSpec, parse_args, resolve_space};

const MAX_TEXT_CHARS: usize = 10_000;
const TEXT_CHUNK_CHARS: usize = 40;
const MIN_REPEAT: u32 = 1;
const MAX_REPEAT: u32 = 50;

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct TypeTextArgs {
    /// The text to type, 1 to 10000 characters
    #[schemars(length(min = 1, max = MAX_TEXT_CHARS))]
    text: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PressKeyArgs {
    /// One character, or a name such as Enter, Tab, Escape, Backspace, ArrowLeft, F5
    key: String,
    /// Modifier keys held during the press: ctrl, alt, shift or meta
    #[serde(default)]
    modifiers: Option<Vec<Modifier>>,
    /// How many times to press it, 1 to 50, default 1
    #[serde(default)]
    #[schemars(range(min = MIN_REPEAT, max = MAX_REPEAT))]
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
        let mut last_shown = None;
        for chunk in chunks {
            let action = KeyboardAction::Type(pb::KeyboardType {
                text: chunk,
                mode: pb::TextEntryMode::Keystrokes as i32,
                delay: None,
            });
            let started = Instant::now();
            let show = last_shown
                .is_none_or(|last: Instant| started.duration_since(last) >= Duration::from_secs(1));
            if show {
                last_shown = Some(started);
                hands
                    .step_shown(Input::Keyboard(action), Shown::only(Kind::Type))
                    .await?;
            } else {
                hands.step(Input::Keyboard(action)).await?;
            }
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
    if !(MIN_REPEAT..=MAX_REPEAT).contains(&repeat) {
        return Err(errors::invalid_input());
    }
    let keys = modifiers(args.modifiers.as_deref());
    let id = resolve_space(call, space).await?;
    call.input(id, move |hands| async move {
        for index in 0..repeat {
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
            if index == 0 {
                hands
                    .step_shown(Input::Keyboard(action), Shown::only(Kind::Key))
                    .await?;
            } else {
                hands.step(Input::Keyboard(action)).await?;
            }
        }
        Ok(json!({}))
    })
    .await
}
