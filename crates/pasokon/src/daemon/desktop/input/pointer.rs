//! Mouse tools built from tracked pointer steps.

use std::time::Duration;

use cua_spacesd_client::pb;
use cua_spacesd_client::pb::pointer_request::Action as PointerAction;
use pasokon_core::CoreError;
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::connections::Call;
use super::super::errors;
use super::hands::Input;
use crate::daemon::server::agent::{SpaceSpec, parse_args, resolve_space};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ClickArgs {
    x: f64,
    y: f64,
    #[serde(default)]
    button: Option<String>,
    #[serde(default)]
    count: Option<u32>,
    #[serde(default)]
    modifiers: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MoveMouseArgs {
    x: f64,
    y: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DragArgs {
    from_x: f64,
    from_y: f64,
    to_x: f64,
    to_y: f64,
    #[serde(default)]
    button: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ScrollArgs {
    x: f64,
    y: f64,
    dx: f64,
    dy: f64,
}

pub(crate) async fn click(call: &Call, space: &SpaceSpec, raw: Value) -> Result<Value, CoreError> {
    let args: ClickArgs = parse_args(raw)?;
    let button = parse_button(args.button.as_deref())?;
    let count = args.count.unwrap_or(1);
    if !(1..=3).contains(&count) {
        return Err(errors::invalid_input());
    }
    if !args.x.is_finite() || !args.y.is_finite() {
        return Err(errors::invalid_input());
    }
    let keys = modifiers(args.modifiers.as_ref())?;
    let id = resolve_space(call, space).await?;
    call.input(id, move |hands| async move {
        let action = PointerAction::Click(pb::PointerClick {
            position: Some(pb::Point {
                x: args.x,
                y: args.y,
            }),
            button,
            count,
            modifiers: keys,
        });
        hands.step(Input::Pointer(action)).await?;
        Ok(json!({}))
    })
    .await
}

pub(crate) async fn move_mouse(
    call: &Call,
    space: &SpaceSpec,
    raw: Value,
) -> Result<Value, CoreError> {
    let args: MoveMouseArgs = parse_args(raw)?;
    if !args.x.is_finite() || !args.y.is_finite() {
        return Err(errors::invalid_input());
    }
    let id = resolve_space(call, space).await?;
    call.input(id, move |hands| async move {
        let action = PointerAction::Move(pb::PointerMove {
            position: Some(pb::Point {
                x: args.x,
                y: args.y,
            }),
            duration: None,
        });
        hands.step(Input::Pointer(action)).await?;
        Ok(json!({}))
    })
    .await
}

pub(crate) async fn drag(call: &Call, space: &SpaceSpec, raw: Value) -> Result<Value, CoreError> {
    let args: DragArgs = parse_args(raw)?;
    let button = parse_button(args.button.as_deref())?;
    if ![args.from_x, args.from_y, args.to_x, args.to_y]
        .into_iter()
        .all(f64::is_finite)
    {
        return Err(errors::invalid_input());
    }
    let id = resolve_space(call, space).await?;
    call.input(id, move |hands| async move {
        let action = PointerAction::Down(pb::PointerDown {
            position: Some(pb::Point {
                x: args.from_x,
                y: args.from_y,
            }),
            button,
        });
        hands.step(Input::Pointer(action)).await?;
        let dx = args.to_x - args.from_x;
        let dy = args.to_y - args.from_y;
        let distance = (dx * dx + dy * dy).sqrt();
        let moves = if distance.is_finite() {
            ((distance / 20.0).ceil() as i64).clamp(5, 40)
        } else {
            40
        };
        for index in 1..=moves {
            tokio::time::sleep(Duration::from_millis(10)).await;
            let fraction = index as f64 / moves as f64;
            let x = args.from_x + dx * fraction;
            let y = args.from_y + dy * fraction;
            let action = PointerAction::Move(pb::PointerMove {
                position: Some(pb::Point { x, y }),
                duration: None,
            });
            hands.step(Input::Pointer(action)).await?;
        }
        let action = PointerAction::Up(pb::PointerUp {
            position: Some(pb::Point {
                x: args.to_x,
                y: args.to_y,
            }),
            button,
        });
        hands.step(Input::Pointer(action)).await?;
        Ok(json!({}))
    })
    .await
}

pub(crate) async fn scroll(call: &Call, space: &SpaceSpec, raw: Value) -> Result<Value, CoreError> {
    let args: ScrollArgs = parse_args(raw)?;
    if ![args.x, args.y, args.dx, args.dy]
        .into_iter()
        .all(f64::is_finite)
    {
        return Err(errors::invalid_input());
    }
    if !(-100.0..=100.0).contains(&args.dx) || !(-100.0..=100.0).contains(&args.dy) {
        return Err(errors::invalid_input());
    }
    let id = resolve_space(call, space).await?;
    call.input(id, move |hands| async move {
        let action = PointerAction::Scroll(pb::PointerScroll {
            position: Some(pb::Point {
                x: args.x,
                y: args.y,
            }),
            delta_x: args.dx,
            delta_y: args.dy,
            unit: pb::ScrollUnit::Line as i32,
        });
        hands.step(Input::Pointer(action)).await?;
        Ok(json!({}))
    })
    .await
}

fn parse_button(name: Option<&str>) -> Result<i32, CoreError> {
    let button = match name.unwrap_or("left") {
        "left" => pb::MouseButton::Left,
        "right" => pb::MouseButton::Right,
        "middle" => pb::MouseButton::Middle,
        _ => return Err(errors::invalid_input()),
    };
    Ok(button as i32)
}

pub(crate) fn modifiers(names: Option<&Vec<String>>) -> Result<Vec<i32>, CoreError> {
    let mut keys = Vec::new();
    if let Some(names) = names {
        for name in names {
            let key = match name.as_str() {
                "ctrl" => pb::Key::Control,
                "alt" => pb::Key::Alt,
                "shift" => pb::Key::Shift,
                "meta" => pb::Key::Meta,
                _ => return Err(errors::invalid_input()),
            };
            keys.push(key as i32);
        }
    }
    Ok(keys)
}
