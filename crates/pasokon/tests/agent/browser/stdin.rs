use serde_json::{Value, json};

use super::support::{TAB, ok_answer, tool};
use crate::support::browser::{data_event, end_event, field_bytes, start_event};
use crate::support::grpc_web::{self, GrpcWebServer, Reply};

#[tokio::test]
async fn browser_stdin_carries_request_and_arguments_hold_nothing_private() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let secret = "s3cr3t-script-value";
    let script = format!("// {secret}\n1");
    let answer = serde_json::to_vec(&ok_answer(json!({"value": 123}))).unwrap();
    let starts = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let inputs = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let closes = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (starts_c, inputs_c, closes_c) = (starts.clone(), inputs.clone(), closes.clone());
    let server = GrpcWebServer::start(move |path, payload| {
        if path.ends_with("/StartProcess") {
            starts_c.lock().unwrap().push(payload.to_vec());
            return Reply::ok(vec![
                start_event(4242),
                data_event(0, &answer),
                end_event(Some(0)),
            ]);
        }
        if path.ends_with("/SendInput") {
            inputs_c.lock().unwrap().push(payload.to_vec());
            return Reply::ok(vec![Vec::new()]);
        }
        if path.ends_with("/CloseStdin") {
            closes_c.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            return Reply::ok(vec![Vec::new()]);
        }
        Reply::error(12)
    })
    .await;
    let client = grpc_web::client(&server.url()).await;
    harness.fake.set_client(id, client);
    let response = tool(
        &harness,
        id,
        "browser_eval",
        json!({"tabId": TAB, "script": script}),
    )
    .await;
    crate::support::assert_json(&response, 200, &json!({"result": {"value": 123}}));
    let starts = starts.lock().unwrap().clone();
    assert_eq!(starts.len(), 1);
    assert!(!grpc_web::contains(&starts[0], secret.as_bytes()));
    let inputs = inputs.lock().unwrap().clone();
    assert_eq!(inputs.len(), 1);
    let process_input = field_bytes(&inputs[0], 2).expect("ProcessInput");
    let stdin = field_bytes(process_input, 1).expect("stdin bytes");
    let request: Value = serde_json::from_slice(stdin).expect("stdin JSON");
    assert_eq!(
        request,
        json!({"tool": "eval", "tabId": TAB, "script": script})
    );
    assert_eq!(closes.load(std::sync::atomic::Ordering::SeqCst), 1);
}
