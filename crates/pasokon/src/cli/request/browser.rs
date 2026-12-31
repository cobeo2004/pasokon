//! Tool arguments for the browser commands.

use std::time::Duration;

use serde_json::{Value, json};

use super::super::args::{
    BrowserClickArgs, BrowserEvalArgs, BrowserOpenArgs, BrowserStateArgs, BrowserTypeArgs,
};
use super::prepare::{
    Action, PrepareError, Prepared, object, read_text, simple, with, with_action,
};

pub(super) fn open_args(args: &BrowserOpenArgs, limit: Duration) -> Result<Prepared, PrepareError> {
    let mut entries = vec![("url", json!(args.url))];
    if args.new_tab {
        entries.push(("newTab", json!(true)));
    }
    Ok(simple("browser_open", object(entries), limit))
}

pub(super) fn state_args(
    args: &BrowserStateArgs,
    limit: Duration,
) -> Result<Prepared, PrepareError> {
    let mut entries = Vec::new();
    with(&mut entries, "tabId", args.tab.as_ref().map(|v| json!(v)));
    Ok(simple("browser_state", object(entries), limit))
}

pub(super) fn click_args(
    args: &BrowserClickArgs,
    limit: Duration,
) -> Result<Prepared, PrepareError> {
    let mut entries: Vec<(&'static str, Value)> = Vec::new();
    match (&args.selector, args.x, args.y) {
        (Some(selector), None, None) => entries.push(("selector", json!(selector))),
        (None, Some(x), Some(y)) => {
            entries.push(("x", json!(x)));
            entries.push(("y", json!(y)));
        }
        _ => {
            return Err(PrepareError::Usage(
                "browser-click needs --selector or x and y".to_string(),
            ));
        }
    }
    with(&mut entries, "tabId", args.tab.as_ref().map(|v| json!(v)));
    with(
        &mut entries,
        "button",
        args.button.as_ref().map(|v| json!(v)),
    );
    with(&mut entries, "count", args.count.map(|v| json!(v)));
    Ok(simple("browser_click", object(entries), limit))
}

pub(super) fn type_args(args: &BrowserTypeArgs, limit: Duration) -> Result<Prepared, PrepareError> {
    let text = read_text(&args.text)?;
    let mut entries = vec![("text", json!(text))];
    with(
        &mut entries,
        "selector",
        args.selector.as_ref().map(|v| json!(v)),
    );
    with(&mut entries, "tabId", args.tab.as_ref().map(|v| json!(v)));
    if args.clear {
        entries.push(("clear", json!(true)));
    }
    if args.submit {
        entries.push(("submit", json!(true)));
    }
    Ok(simple("browser_type", object(entries), limit))
}

pub(super) fn eval_args(args: &BrowserEvalArgs, limit: Duration) -> Result<Prepared, PrepareError> {
    let script = read_text(&args.script)?;
    let mut entries = vec![("script", json!(script))];
    with(&mut entries, "tabId", args.tab.as_ref().map(|v| json!(v)));
    let prepared = simple("browser_eval", object(entries), limit);
    Ok(with_action(prepared, Action::Eval))
}
