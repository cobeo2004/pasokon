//! Tool arguments for the look, manage and input commands.

use std::path::PathBuf;
use std::time::Duration;

use serde_json::json;

use super::super::args::{
    ClickArgs, DragArgs, LaunchAppArgs, MoveMouseArgs, PressKeyArgs, ScreenshotArgs, ScrollArgs,
    SetWindowFrameArgs, TypeTextArgs, WindowIdArgs,
};
use super::super::input;
use super::{Action, PrepareError, Prepared, object, simple, with, with_action};

pub(super) fn window_args(
    tool: &'static str,
    args: &WindowIdArgs,
    limit: Duration,
) -> Result<Prepared, PrepareError> {
    Ok(simple(
        tool,
        object(vec![("windowId", json!(args.window_id))]),
        limit,
    ))
}

pub(super) fn frame_args(
    args: &SetWindowFrameArgs,
    limit: Duration,
) -> Result<Prepared, PrepareError> {
    Ok(simple(
        "set_window_frame",
        object(vec![
            ("windowId", json!(args.window_id)),
            ("x", json!(args.x)),
            ("y", json!(args.y)),
            ("width", json!(args.width)),
            ("height", json!(args.height)),
        ]),
        limit,
    ))
}

pub(super) fn launch_args(args: &LaunchAppArgs, limit: Duration) -> Result<Prepared, PrepareError> {
    let mut entries = vec![("name", json!(args.name))];
    if !args.args.is_empty() {
        entries.push(("args", json!(args.args)));
    }
    Ok(simple("launch_app", object(entries), limit))
}

pub(super) fn screenshot_args(
    args: &ScreenshotArgs,
    json: bool,
    limit: Duration,
) -> Result<Prepared, PrepareError> {
    let output = args.output.as_ref().map(PathBuf::from);
    if output.is_none() && !json {
        return Err(PrepareError::Usage(
            "screenshot needs --output or --json".to_string(),
        ));
    }
    let prepared = simple("screenshot", object(Vec::new()), limit);
    Ok(with_action(prepared, Action::Screenshot { output }))
}

pub(super) fn click_args(args: &ClickArgs, limit: Duration) -> Result<Prepared, PrepareError> {
    let mut entries = vec![("x", json!(args.x)), ("y", json!(args.y))];
    with(
        &mut entries,
        "button",
        args.button.as_ref().map(|v| json!(v)),
    );
    with(&mut entries, "count", args.count.map(|v| json!(v)));
    if !args.modifiers.is_empty() {
        entries.push(("modifiers", json!(args.modifiers)));
    }
    Ok(simple("click", object(entries), limit))
}

pub(super) fn move_args(args: &MoveMouseArgs, limit: Duration) -> Result<Prepared, PrepareError> {
    Ok(simple(
        "move_mouse",
        object(vec![("x", json!(args.x)), ("y", json!(args.y))]),
        limit,
    ))
}

pub(super) fn drag_args(args: &DragArgs, limit: Duration) -> Result<Prepared, PrepareError> {
    let mut entries = vec![
        ("fromX", json!(args.from_x)),
        ("fromY", json!(args.from_y)),
        ("toX", json!(args.to_x)),
        ("toY", json!(args.to_y)),
    ];
    with(
        &mut entries,
        "button",
        args.button.as_ref().map(|v| json!(v)),
    );
    Ok(simple("drag", object(entries), limit))
}

pub(super) fn scroll_args(args: &ScrollArgs, limit: Duration) -> Result<Prepared, PrepareError> {
    if args.dx.is_none() && args.dy.is_none() {
        return Err(PrepareError::Usage("scroll needs --dx or --dy".to_string()));
    }
    let dx = args.dx.unwrap_or(0.0);
    let dy = args.dy.unwrap_or(0.0);
    Ok(simple(
        "scroll",
        object(vec![
            ("x", json!(args.x)),
            ("y", json!(args.y)),
            ("dx", json!(dx)),
            ("dy", json!(dy)),
        ]),
        limit,
    ))
}

pub(super) fn type_args(args: &TypeTextArgs, limit: Duration) -> Result<Prepared, PrepareError> {
    let text = read_text(&args.text)?;
    Ok(simple(
        "type_text",
        object(vec![("text", json!(text))]),
        limit,
    ))
}

pub(super) fn press_args(args: &PressKeyArgs, limit: Duration) -> Result<Prepared, PrepareError> {
    let mut entries = vec![("key", json!(args.key))];
    if !args.modifiers.is_empty() {
        entries.push(("modifiers", json!(args.modifiers)));
    }
    with(&mut entries, "repeat", args.repeat.map(|v| json!(v)));
    Ok(simple("press_key", object(entries), limit))
}

fn read_text(value: &str) -> Result<String, PrepareError> {
    input::text(value).map_err(|error| match error {
        input::InputError::Terminal => {
            PrepareError::Usage("content is needed on stdin, but stdin is a terminal".to_string())
        }
        input::InputError::Client(error) => PrepareError::Error(error),
    })
}
