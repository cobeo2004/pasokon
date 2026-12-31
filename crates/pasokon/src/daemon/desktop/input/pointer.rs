//! Mouse tools built from tracked pointer steps.

use std::time::Duration;

use cua_spacesd_client::pb;
use cua_spacesd_client::pb::pointer_request::Action as PointerAction;
use pasokon_core::CoreError;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::call::Call;
use super::super::errors;
use super::super::viewer::{Kind, Shown};
use super::actions::Input;
use super::buttons::{Button, Modifier, modifiers};
use crate::daemon::server::agent::{SpaceSpec, parse_args, resolve_space};

const MIN_CLICK_COUNT: u32 = 1;
const MAX_CLICK_COUNT: u32 = 3;
const MIN_SCROLL: f64 = -100.0;
const MAX_SCROLL: f64 = 100.0;

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ClickArgs {
    /// The x coordinate in pixels
    x: f64,
    /// The y coordinate in pixels
    y: f64,
    /// The mouse button to click, default left
    #[serde(default)]
    button: Option<Button>,
    /// How many clicks, 1 to 3, default 1
    #[serde(default)]
    #[schemars(range(min = MIN_CLICK_COUNT, max = MAX_CLICK_COUNT))]
    count: Option<u32>,
    /// Modifier keys held during the click: ctrl, alt, shift or meta
    #[serde(default)]
    modifiers: Option<Vec<Modifier>>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct MoveMouseArgs {
    /// The x coordinate in pixels
    x: f64,
    /// The y coordinate in pixels
    y: f64,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct DragArgs {
    /// The start x coordinate in pixels
    from_x: f64,
    /// The start y coordinate in pixels
    from_y: f64,
    /// The end x coordinate in pixels
    to_x: f64,
    /// The end y coordinate in pixels
    to_y: f64,
    /// The mouse button to drag with, default left
    #[serde(default)]
    button: Option<Button>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ScrollArgs {
    /// The x coordinate in pixels
    x: f64,
    /// The y coordinate in pixels
    y: f64,
    /// Horizontal lines to scroll, -100 to 100
    #[schemars(range(min = MIN_SCROLL, max = MAX_SCROLL))]
    dx: f64,
    /// Vertical lines to scroll, -100 to 100
    #[schemars(range(min = MIN_SCROLL, max = MAX_SCROLL))]
    dy: f64,
}

pub(crate) async fn click(call: &Call, space: &SpaceSpec, raw: Value) -> Result<Value, CoreError> {
    let args: ClickArgs = parse_args(raw)?;
    let button = args.button.unwrap_or(Button::Left).code();
    let count = args.count.unwrap_or(1);
    if !(MIN_CLICK_COUNT..=MAX_CLICK_COUNT).contains(&count) {
        return Err(errors::invalid_input());
    }
    if !args.x.is_finite() || !args.y.is_finite() {
        return Err(errors::invalid_input());
    }
    let keys = modifiers(args.modifiers.as_deref());
    let shown = Shown::point(Kind::click(button, count), args.x, args.y);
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
        hands.step_shown(Input::Pointer(action), shown).await?;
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
    let shown = Shown::point(Kind::Move, args.x, args.y);
    call.input(id, move |hands| async move {
        let action = PointerAction::Move(pb::PointerMove {
            position: Some(pb::Point {
                x: args.x,
                y: args.y,
            }),
            duration: None,
        });
        hands.step_shown(Input::Pointer(action), shown).await?;
        Ok(json!({}))
    })
    .await
}

pub(crate) async fn drag(call: &Call, space: &SpaceSpec, raw: Value) -> Result<Value, CoreError> {
    let args: DragArgs = parse_args(raw)?;
    let button = args.button.unwrap_or(Button::Left).code();
    if ![args.from_x, args.from_y, args.to_x, args.to_y]
        .into_iter()
        .all(f64::is_finite)
    {
        return Err(errors::invalid_input());
    }
    let id = resolve_space(call, space).await?;
    let shown = Shown::drag((args.from_x, args.from_y), (args.to_x, args.to_y));
    call.input(id, move |hands| async move {
        let action = PointerAction::Down(pb::PointerDown {
            position: Some(pb::Point {
                x: args.from_x,
                y: args.from_y,
            }),
            button,
        });
        hands.step_shown(Input::Pointer(action), shown).await?;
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
    if !(MIN_SCROLL..=MAX_SCROLL).contains(&args.dx)
        || !(MIN_SCROLL..=MAX_SCROLL).contains(&args.dy)
    {
        return Err(errors::invalid_input());
    }
    let id = resolve_space(call, space).await?;
    let shown = Shown::point(Kind::Scroll, args.x, args.y);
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
        hands.step_shown(Input::Pointer(action), shown).await?;
        Ok(json!({}))
    })
    .await
}
