//! One tool call from the script to the daemon, and requestHumanTakeover.

use std::sync::Arc;
use std::time::Duration;

use rquickjs::{Ctx, Function, Value as JsValue};
use serde_json::Value;

use super::bridge;
use super::clock::Clock;
use super::issued::Issued;
use super::json;
use super::limits::{ARGUMENT_BYTES, MAX_CALLS, TOOL_LIMIT_SECONDS};
use super::session::Session;
use super::stop::Reason;

/// How one script tool call ended.
pub enum Outcome {
    Value(String),
    Error(Issued),
    HardStop,
}

pub async fn run(session: Arc<Session>, tool: &'static str, args: Value) -> Outcome {
    if tool == "request_human_takeover" {
        return takeover(session, args).await;
    }
    normal(session, tool, args).await
}

async fn normal(session: Arc<Session>, tool: &'static str, args: Value) -> Outcome {
    let stop = session.stop();
    let read = session.takeover.read().await;
    let permit = match session.slots.acquire().await {
        Ok(permit) => permit,
        Err(_) => return Outcome::HardStop,
    };
    if stop.is_set() {
        return Outcome::HardStop;
    }
    let epoch = session.epoch();
    session.record_sent();
    let result = session
        .client
        .call_at(
            tool,
            args,
            Duration::from_secs(TOOL_LIMIT_SECONDS),
            Some(epoch),
        )
        .await;
    drop(permit);
    drop(read);
    match result {
        Ok(answer) => {
            if answer.note_waiting {
                session.mark_note_waiting();
            }
            if tool == "takeover_status" {
                session.clear_note_waiting();
            }
            match serde_json::to_string(&answer.result) {
                Ok(text) => Outcome::Value(text),
                Err(_) => Outcome::Error(session.issue(
                    "script_error",
                    "The result could not be written as JSON.",
                    Some(tool),
                )),
            }
        }
        Err(error) if error.code == "human_in_control" => {
            stop.set(Reason::new("human_in_control", error.message));
            Outcome::HardStop
        }
        Err(error) => Outcome::Error(session.issue(error.code, error.message, Some(tool))),
    }
}

async fn takeover(session: Arc<Session>, args: Value) -> Outcome {
    let stop = session.stop();
    let write = session.takeover.write().await;
    if stop.is_set() {
        return Outcome::HardStop;
    }
    let pause = Pause::new(session.clock());
    session.prompt_takeover();
    session.record_sent();
    let result = crate::client::takeover::request_human(&session.client, args, false).await;
    let outcome = match result {
        Ok(answer) => match answer.get("state").and_then(Value::as_str) {
            Some("agent_in_control") => {
                session.clear_note_waiting();
                if let Some(epoch) = answer.get("epoch").and_then(Value::as_u64) {
                    session.set_epoch(epoch);
                }
                let value = serde_json::json!({
                    "handedBack": true,
                    "humanNote": human_note(&answer),
                });
                match serde_json::to_string(&value) {
                    Ok(text) => Outcome::Value(text),
                    Err(_) => Outcome::Error(session.issue(
                        "script_error",
                        "The result could not be written as JSON.",
                        Some("request_human_takeover"),
                    )),
                }
            }
            _ => Outcome::Error(unknown_answer(&session)),
        },
        Err(error) if error.code == "takeover_timeout" => {
            stop.set(Reason::new("takeover_timeout", error.message));
            Outcome::HardStop
        }
        Err(error) if error.code == "human_in_control" => {
            stop.set(Reason::new("human_in_control", error.message));
            Outcome::HardStop
        }
        Err(error) => {
            Outcome::Error(session.issue(error.code, error.message, Some("request_human_takeover")))
        }
    };
    drop(pause);
    drop(write);
    outcome
}

fn human_note(answer: &Value) -> Value {
    let Some(notes) = answer.get("notes").and_then(Value::as_array) else {
        return Value::Null;
    };
    let joined: Vec<&str> = notes.iter().filter_map(Value::as_str).collect();
    if joined.is_empty() {
        Value::Null
    } else {
        Value::String(joined.join("\n"))
    }
}

fn unknown_answer(session: &Session) -> Issued {
    session.issue(
        "backend_failed",
        "The service gave an answer pasokon does not understand.",
        Some("request_human_takeover"),
    )
}

struct Pause {
    clock: Arc<Clock>,
}

impl Pause {
    fn new(clock: Arc<Clock>) -> Self {
        clock.pause();
        Self { clock }
    }
}

impl Drop for Pause {
    fn drop(&mut self) {
        self.clock.resume();
    }
}

pub fn call_function<'js>(
    ctx: Ctx<'js>,
    session: Arc<Session>,
    tools: Arc<Vec<(&'static str, String)>>,
) -> rquickjs::Result<Function<'js>> {
    Function::new(
        ctx,
        move |ctx: Ctx<'js>, tool: String, args_json: String| -> rquickjs::Result<JsValue<'js>> {
            let Some(tool) = resolve(&tools, &tool) else {
                let issued = session.issue("invalid_input", "There is no such tool.", None);
                return bridge::rejected(ctx, &issued);
            };
            if args_json.len() > ARGUMENT_BYTES {
                let issued =
                    session.issue("invalid_input", "The arguments are too large.", Some(tool));
                return bridge::rejected(ctx, &issued);
            }
            if json::too_many_values(&args_json) {
                let issued = session.issue(
                    "invalid_input",
                    "The arguments hold too many values.",
                    Some(tool),
                );
                return bridge::rejected(ctx, &issued);
            }
            let parsed: Value = match serde_json::from_str(&json::well_formed(&args_json)) {
                Ok(value) => value,
                Err(_) => {
                    let issued = session.issue(
                        "invalid_input",
                        "The arguments could not be written as JSON.",
                        Some(tool),
                    );
                    return bridge::rejected(ctx, &issued);
                }
            };
            let number = session.next_call_number();
            if number > MAX_CALLS {
                session.stop().set(Reason::tool_call_limit_exceeded());
                let (promise, _resolve, _reject) = ctx.promise()?;
                return Ok(promise.into_value());
            }
            let (promise, resolve, reject) = ctx.promise()?;
            let guard = session.enter_active();
            let future_ctx = ctx.clone();
            let future_session = Arc::clone(&session);
            ctx.spawn(async move {
                let _guard = guard;
                let stop = future_session.stop();
                match run(future_session, tool, parsed).await {
                    // The heap has no room for the answer, so the script can never hear of it.
                    Outcome::Value(text) => {
                        if resolve.call::<_, ()>((text,)).is_err() {
                            let _ = future_ctx.catch();
                            stop.set(Reason::out_of_memory());
                            std::future::pending::<()>().await;
                        }
                    }
                    Outcome::Error(issued) => {
                        bridge::reject_marker(&future_ctx, &reject, &issued);
                    }
                    Outcome::HardStop => {
                        std::future::pending::<()>().await;
                    }
                }
            });
            Ok(promise.into_value())
        },
    )
}

fn resolve(tools: &[(&'static str, String)], name: &str) -> Option<&'static str> {
    tools
        .iter()
        .find(|(tool, _)| *tool == name)
        .map(|(tool, _)| *tool)
}

pub fn issue_function<'js>(
    ctx: Ctx<'js>,
    session: Arc<Session>,
) -> rquickjs::Result<Function<'js>> {
    Function::new(
        ctx,
        move |code: String, message: String, tool: String| -> String {
            let issued = session.issue(
                code,
                message,
                if tool.is_empty() {
                    None
                } else {
                    Some(tool.as_str())
                },
            );
            issued.marker()
        },
    )
}
