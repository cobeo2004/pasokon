use serde_json::json;

use crate::support::harness;
use crate::support::input_decode::PointerCall;

#[tokio::test]
async fn watching_close_does_not_lift_an_agent_drag() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let gate = harness.front.state.delay_pointer_at(4);
    let drag = harness.spawn_tool(
        "drag",
        id,
        json!({"fromX": 0.0, "fromY": 0.0, "toX": 100.0, "toY": 0.0}),
    );
    harness
        .front
        .state
        .wait(|state| (state.pointers.lock().unwrap().len() >= 4).then_some(()))
        .await;
    let before = harness.front.state.pointers.lock().unwrap().len();
    assert_eq!(before, 4);
    let mut stream = harness.open(id, "panel", &["h264"]).await.expect_stream();
    stream.record().await.expect("opened");
    harness.front.media.wait_connections(1).await;
    drop(stream);
    harness
        .front
        .state
        .wait(|state| (!state.closes.lock().unwrap().is_empty()).then_some(()))
        .await;
    assert_eq!(
        harness.front.state.pointers.lock().unwrap().len(),
        before,
        "closing a watching viewer must send no Up"
    );
    gate.notify_one();
    let response = drag.await.expect("drag task");
    assert_eq!(response.status, 200, "body: {}", response.text());
    let pointers = harness.front.state.pointers.lock().unwrap().clone();
    assert!(matches!(pointers[3], PointerCall::Down { .. }));
    assert!(
        pointers[4..]
            .iter()
            .all(|call| !matches!(call, PointerCall::Up { x: None, .. })),
        "{pointers:?}"
    );
}

#[tokio::test]
async fn replacement_does_not_lift_an_agent_press() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let gate = harness.front.state.delay_pointer_at(4);
    let drag = harness.spawn_tool(
        "drag",
        id,
        json!({"fromX": 0.0, "fromY": 0.0, "toX": 100.0, "toY": 0.0}),
    );
    harness
        .front
        .state
        .wait(|state| (state.pointers.lock().unwrap().len() >= 4).then_some(()))
        .await;
    let before = harness.front.state.pointers.lock().unwrap().len();
    let mut first = harness.open(id, "panel", &["h264"]).await.expect_stream();
    first.record().await.expect("opened first");
    let mut second = harness.open(id, "tab", &["h264"]).await.expect_stream();
    second.record().await.expect("opened second");
    let ended = first.record().await.expect("first ended");
    assert_eq!(ended.kind(), "ended");
    assert_eq!(ended.why(), "replaced");
    assert_eq!(
        harness.front.state.pointers.lock().unwrap().len(),
        before,
        "replacing a watching viewer must send no Up"
    );
    gate.notify_one();
    let response = drag.await.expect("drag task");
    assert_eq!(response.status, 200, "body: {}", response.text());
    let after_drag = harness.front.state.pointers.lock().unwrap().len();
    assert!(
        harness
            .front
            .state
            .pointers
            .lock()
            .unwrap()
            .iter()
            .skip(before)
            .all(|call| !matches!(call, PointerCall::Up { x: None, .. }))
    );
    drop(second);
    harness
        .front
        .state
        .wait(|state| (state.closes.lock().unwrap().len() >= 2).then_some(()))
        .await;
    assert_eq!(
        harness.front.state.pointers.lock().unwrap().len(),
        after_drag
    );
}

#[tokio::test]
async fn closing_after_hand_back_sends_nothing_more() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let epoch = harness.take(id).await;
    let mut stream = harness.open(id, "panel", &["h264"]).await.expect_stream();
    stream.record().await.expect("opened");
    harness.front.media.wait_connections(1).await;
    let response = harness.hand_back(id, epoch).await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    let pointers = harness.front.state.pointers.lock().unwrap().len();
    let keyboards = harness.front.state.keyboards.lock().unwrap().len();
    drop(stream);
    harness
        .front
        .state
        .wait(|state| (!state.closes.lock().unwrap().is_empty()).then_some(()))
        .await;
    assert_eq!(harness.front.state.pointers.lock().unwrap().len(), pointers);
    assert_eq!(
        harness.front.state.keyboards.lock().unwrap().len(),
        keyboards
    );
}
