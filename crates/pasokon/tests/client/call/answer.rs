use std::time::Duration;

use serde_json::{Value, json};
use tempfile::TempDir;

use super::super::daemon_file::write_info;
use super::support::{BAD_ANSWER, check, client, none};
use crate::support::{Prepared, Reply, response};

fn ok_answer(result: Value, note_waiting: Option<Value>) -> Vec<u8> {
    let mut body = json!({"result": result});
    if let Some(note_waiting) = note_waiting
        && let Some(object) = body.as_object_mut()
    {
        object.insert("noteWaiting".to_string(), note_waiting);
    }
    response(200, body.to_string().as_bytes())
}

#[tokio::test]
async fn call_reports_a_waiting_note_and_tool_returns_only_the_result() {
    let server = Prepared::start(|_, _| {
        Reply::Bytes(ok_answer(json!({"ok": true}), Some(Value::Bool(true))))
    })
    .await;
    let temp = TempDir::new().expect("temp dir");
    write_info(temp.path(), server.port, std::process::id(), "file-token");
    let daemon = client(temp.path(), "agent-call", None, none());

    let answer = daemon
        .call("space_info", json!({}), Duration::from_secs(5))
        .await
        .expect("answer");
    assert_eq!(answer.result, json!({"ok": true}));
    assert!(answer.note_waiting);

    let result = daemon
        .tool("space_info", json!({}), Duration::from_secs(5))
        .await
        .expect("tool result");
    assert_eq!(result, json!({"ok": true}));
}

#[tokio::test]
async fn call_treats_a_missing_note_waiting_as_false() {
    let server = Prepared::start(|_, _| Reply::Bytes(ok_answer(json!({"ok": true}), None))).await;
    let temp = TempDir::new().expect("temp dir");
    write_info(temp.path(), server.port, std::process::id(), "file-token");
    let daemon = client(temp.path(), "agent-call", None, none());
    let answer = daemon
        .call("space_info", json!({}), Duration::from_secs(5))
        .await
        .expect("answer");
    assert_eq!(answer.result, json!({"ok": true}));
    assert!(!answer.note_waiting);
}

#[tokio::test]
async fn call_refuses_a_note_waiting_that_is_not_a_boolean() {
    for wrong in [json!("true"), json!(1), json!(null), json!([]), json!({})] {
        let server =
            Prepared::start(move |_, _| Reply::Bytes(ok_answer(json!({}), Some(wrong.clone()))))
                .await;
        let temp = TempDir::new().expect("temp dir");
        write_info(temp.path(), server.port, std::process::id(), "file-token");
        let daemon = client(temp.path(), "agent-call", None, none());
        let error = daemon
            .call("space_info", json!({}), Duration::from_secs(5))
            .await
            .err()
            .expect("wrong type");
        check(&error, "backend_failed", BAD_ANSWER);
    }
}
