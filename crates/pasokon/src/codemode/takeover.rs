//! Asking a person for control from a script.

use std::sync::Arc;

use serde_json::Value;

use super::calls::Outcome;
use super::clock::Clock;
use super::issued::Issued;
use super::session::Session;
use super::stop::Reason;

pub(super) async fn takeover(session: Arc<Session>, args: Value) -> Outcome {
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
