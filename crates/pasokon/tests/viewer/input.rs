use cua_spacesd_client::pb;
use pasokon_core::SpaceId;
use serde_json::json;

use crate::support::harness;
use crate::support::harness::Harness;
use crate::support::input_decode::PointerCall;
use crate::support::stream::ViewerSocket;

pub struct Live {
    pub harness: Harness,
    pub id: SpaceId,
    pub epoch: u64,
    pub viewer_id: String,
    pub stream: ViewerSocket,
}

pub async fn lived() -> Live {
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

#[tokio::test]
async fn moves_join_buttons_scroll_and_lift_on_first_input() {
    let live = lived().await;
    let h = &live.harness;
    let response = h
        .input(
            &live.viewer_id,
            live.epoch,
            json!([
                {"kind": "move", "x": 0.0, "y": 0.0, "mods": []},
                {"kind": "move", "x": 0.5, "y": 0.5, "mods": []},
            ]),
        )
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert_eq!(response.json(), json!({}));
    let pointers = h.front.state.pointers.lock().unwrap().clone();
    assert_eq!(pointers.len(), 4, "{pointers:?}");
    assert_eq!(
        pointers[0],
        PointerCall::Up {
            x: None,
            y: None,
            button: pb::MouseButton::Left as u64
        }
    );
    assert_eq!(
        pointers[3],
        PointerCall::Move {
            x: Some(640.0),
            y: Some(400.0)
        }
    );
    let keyboards = h.front.state.keyboards.lock().unwrap().clone();
    assert_eq!(keyboards.len(), 4, "{keyboards:?}");

    let before = h.front.state.pointers.lock().unwrap().len();
    let response = h
        .input(
            &live.viewer_id,
            live.epoch,
            json!([
                {"kind": "button", "button": "left", "down": true, "x": 0.25, "y": 0.5, "mods": []},
                {"kind": "move", "x": 1.0, "y": 1.0, "mods": []},
                {"kind": "move", "x": 0.5, "y": 0.5, "mods": []},
                {"kind": "button", "button": "left", "down": false, "x": 0.25, "y": 0.5, "mods": []},
            ]),
        )
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    let pointers = h.front.state.pointers.lock().unwrap().clone();
    let fresh = &pointers[before..];
    assert_eq!(fresh.len(), 4, "{fresh:?}");
    assert_eq!(
        fresh[0],
        PointerCall::Down {
            x: Some(320.0),
            y: Some(400.0),
            button: pb::MouseButton::Left as u64
        }
    );
    assert_eq!(
        fresh[1],
        PointerCall::Move {
            x: Some(1279.0),
            y: Some(799.0)
        }
    );
    assert_eq!(
        fresh[2],
        PointerCall::Move {
            x: Some(640.0),
            y: Some(400.0)
        }
    );
    assert!(matches!(fresh[3], PointerCall::Up { x: Some(320.0), .. }));

    let before = h.front.state.pointers.lock().unwrap().len();
    let response = h
        .input(
            &live.viewer_id,
            live.epoch,
            json!([
                {"kind": "scroll", "x": 0.0, "y": 0.0, "dx": 0.0, "dy": 10.0, "mods": []},
                {"kind": "scroll", "x": 0.0, "y": 0.0, "dx": 0.0, "dy": 10.0, "mods": []},
                {"kind": "scroll", "x": 0.0, "y": 0.0, "dx": 0.0, "dy": 10.0, "mods": []},
                {"kind": "scroll", "x": 0.0, "y": 0.0, "dx": 0.0, "dy": 10.0, "mods": []},
            ]),
        )
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    let pointers = h.front.state.pointers.lock().unwrap().clone();
    let fresh = &pointers[before..];
    assert_eq!(fresh.len(), 1, "{fresh:?}");
    assert!(matches!(
        fresh[0],
        PointerCall::Scroll {
            dx: 0.0,
            dy: 1.0,
            unit: 1,
            ..
        }
    ));
    let before = h.front.state.pointers.lock().unwrap().len();
    let response = h
        .input(
            &live.viewer_id,
            live.epoch,
            json!([
                {"kind": "scroll", "x": 0.0, "y": 0.0, "dx": 0.0, "dy": -50.0, "mods": []},
                {"kind": "scroll", "x": 0.0, "y": 0.0, "dx": 0.0, "dy": 5.0, "mods": []},
            ]),
        )
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    let pointers = h.front.state.pointers.lock().unwrap().clone();
    let fresh = &pointers[before..];
    assert_eq!(fresh.len(), 1, "{fresh:?}");
    assert!(matches!(fresh[0], PointerCall::Scroll { dy: -1.0, .. }));
    drop(live.stream);
}
