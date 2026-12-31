use cua_spacesd_client::pb;
use serde_json::json;

use crate::support::harness::{self, Harness};
use crate::support::input_decode::{KeyCall, KeyboardCall, PointerCall};
use crate::support::stream::ViewerSocket;

pub(crate) struct Live {
    pub(crate) harness: Harness,
    pub(crate) id: pasokon_core::SpaceId,
    pub(crate) epoch: u64,
    pub(crate) viewer_id: String,
    pub(crate) stream: ViewerSocket,
}

pub(crate) async fn lived() -> Live {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let epoch = harness.take(id).await;
    let mut stream = harness.open(id, "panel", &["h264"]).await.expect_stream();
    let viewer_id = stream
        .record()
        .await
        .expect("opened")
        .viewer_id()
        .to_string();
    harness.front.media.wait_connections(1).await;
    Live {
        harness,
        id,
        epoch,
        viewer_id,
        stream,
    }
}

pub(crate) async fn init(live: &Live) {
    let response = live
        .harness
        .input(
            &live.viewer_id,
            live.epoch,
            json!([{"kind":"move","x":0.0,"y":0.0,"mods":[]}]),
        )
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
}

pub(crate) fn key_down(key: &str, code: &str) -> serde_json::Value {
    json!({"kind":"key","key":key,"code":code,"down":true,"repeat":false,"mods":[]})
}

#[tokio::test]
async fn viewer_closed_with_keys_held_lifts_them() {
    let live = lived().await;
    init(&live).await;
    let before = live.harness.front.state.keyboards.lock().unwrap().len();
    let response = live
        .harness
        .input(&live.viewer_id, live.epoch, json!([key_down("a", "KeyA")]))
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    drop(live.stream);
    live.harness
        .front
        .state
        .wait(|state| (!state.closes.lock().unwrap().is_empty()).then_some(()))
        .await;
    let keyboards = live.harness.front.state.keyboards.lock().unwrap().clone();
    assert!(
        keyboards[before..].contains(&KeyboardCall::Up {
            key: Some(KeyCall::Character("a".to_string()))
        }),
        "{keyboards:?}"
    );
    live.harness
        .front
        .state
        .wait(|state| {
            (state
                .pointers
                .lock()
                .unwrap()
                .iter()
                .filter(|call| matches!(call, PointerCall::Up { .. }))
                .count()
                >= 3)
                .then_some(())
        })
        .await;
}

#[tokio::test]
async fn first_input_lifts_an_ordinary_key_an_agent_left_down() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    harness.server.fail_next_release();
    harness.front.state.fail_keyboard_at(5, 13);
    let response = harness.tool_id("press_key", id, json!({"key": "a"})).await;
    assert_eq!(response.status, 500, "body: {}", response.text());
    let epoch = harness.take(id).await;
    let mut stream = harness.open(id, "panel", &["h264"]).await.expect_stream();
    let viewer_id = stream
        .record()
        .await
        .expect("opened")
        .viewer_id()
        .to_string();
    harness.front.media.wait_connections(1).await;
    let before = harness.front.state.keyboards.lock().unwrap().len();
    let response = harness
        .input(
            &viewer_id,
            epoch,
            json!([{"kind":"move","x":0.0,"y":0.0,"mods":[]}]),
        )
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    let keyboards = harness.front.state.keyboards.lock().unwrap().clone();
    let fresh = &keyboards[before..];
    assert_eq!(
        fresh[0],
        KeyboardCall::Up {
            key: Some(KeyCall::Named(pb::Key::A as i32))
        },
        "{fresh:?}"
    );
    assert_eq!(
        fresh[1],
        KeyboardCall::Up {
            key: Some(KeyCall::Named(pb::Key::Shift as i32))
        }
    );
    drop(stream);
}

#[tokio::test]
async fn hand_back_lifts_held_keys_before_the_owner_changes() {
    let live = lived().await;
    init(&live).await;
    let response = live
        .harness
        .input(&live.viewer_id, live.epoch, json!([key_down("a", "KeyA")]))
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    let before = live.harness.front.state.keyboards.lock().unwrap().len();
    let response = live.harness.hand_back(live.id, live.epoch).await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    let keyboards = live.harness.front.state.keyboards.lock().unwrap().clone();
    assert!(
        keyboards[before..].contains(&KeyboardCall::Up {
            key: Some(KeyCall::Character("a".to_string()))
        }),
        "the key was lifted before hand back answered: {keyboards:?}"
    );
    let space = live
        .harness
        .hub
        .snapshot()
        .spaces
        .into_iter()
        .find(|space| space.id == live.id)
        .expect("space");
    assert_eq!(space.lease.owner, pasokon_core::Owner::Agent);
    assert_eq!(space.lease.epoch, live.epoch + 1);
    let pointers_before = live.harness.front.state.pointers.lock().unwrap().len();
    let response = live
        .harness
        .input(
            &live.viewer_id,
            live.epoch,
            json!([{"kind":"move","x":0.5,"y":0.5,"mods":[]}]),
        )
        .await;
    assert_eq!(response.status, 409, "body: {}", response.text());
    assert_eq!(response.json()["error"]["code"], "stale_lease");
    assert_eq!(
        live.harness.front.state.pointers.lock().unwrap().len(),
        pointers_before
    );
    drop(live.stream);
}

#[tokio::test]
async fn agent_first_step_after_hand_back_lifts_what_is_left() {
    let live = lived().await;
    init(&live).await;
    let response = live
        .harness
        .input(&live.viewer_id, live.epoch, json!([key_down("a", "KeyA")]))
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    live.harness.front.state.fail_next_keyboard(13);
    let response = live.harness.hand_back(live.id, live.epoch).await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    let before = live.harness.front.state.keyboards.lock().unwrap().len();
    let response = live
        .harness
        .tool_id("move_mouse", live.id, json!({"x": 1.0, "y": 1.0}))
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    let keyboards = live.harness.front.state.keyboards.lock().unwrap().clone();
    assert_eq!(
        keyboards[before],
        KeyboardCall::Up {
            key: Some(KeyCall::Character("a".to_string()))
        },
        "{:?}",
        &keyboards[before..]
    );
    drop(live.stream);
}
