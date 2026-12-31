use pasokon::daemon::Clock;
use serde_json::json;

use super::input::lived;

#[tokio::test]
async fn bad_batches_stale_epoch_and_activity_version() {
    let live = lived().await;
    let h = &live.harness;
    let before = h.front.state.pointers.lock().unwrap().len();
    for events in [
        json!([
            {"kind":"move","x":0.0,"y":0.0,"mods":[]},
            {"kind":"move","x":1.5,"y":0.0,"mods":[]},
        ]),
        json!(vec![json!({"kind":"move","x":0.0,"y":0.0,"mods":[]}); 65]),
        json!([{"kind":"scroll","x":0.0,"y":0.0,"dx":100_001.0,"dy":0.0,"mods":[]}]),
        json!([{"kind":"key","key":"a".repeat(65),"code":"KeyA","down":true,"repeat":false,"mods":[]}]),
        json!([{"kind":"key","key":"a","code":"KeyA","down":true,"repeat":false,"mods":["hyper"]}]),
        json!([{"kind":"key","key":"a","code":"KeyA","down":true,"repeat":false,"mods":[],"extra":1}]),
        json!([{"kind":"key","key":"a","code":"KeyA","down":true,"repeat":false}]),
    ] {
        let response = h.input(&live.viewer_id, live.epoch, events).await;
        assert_eq!(response.status, 400, "body: {}", response.text());
        assert_eq!(response.json()["error"]["code"], "invalid_input");
    }
    assert_eq!(h.front.state.pointers.lock().unwrap().len(), before);
    let response = h
        .input(
            &live.viewer_id,
            live.epoch - 1,
            json!([{"kind":"move","x":0.0,"y":0.0,"mods":[]}]),
        )
        .await;
    assert_eq!(response.status, 409, "body: {}", response.text());
    assert_eq!(response.json()["error"]["code"], "stale_lease");
    assert_eq!(
        response.json()["error"]["message"],
        "The lease has changed."
    );
    assert_eq!(h.front.state.pointers.lock().unwrap().len(), before);

    let version = h.hub.version();
    let before_active = h
        .hub
        .snapshot()
        .spaces
        .into_iter()
        .find(|space| space.id == live.id)
        .expect("space")
        .last_active_at;
    h.clock.advance(2_500);
    let response = h
        .input(
            &live.viewer_id,
            live.epoch,
            json!([{"kind":"move","x":0.0,"y":0.0,"mods":[]}]),
        )
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert_eq!(h.hub.version(), version, "input must not wake long polls");
    let after_active = h
        .hub
        .snapshot()
        .spaces
        .into_iter()
        .find(|space| space.id == live.id)
        .expect("space")
        .last_active_at;
    assert!(after_active > before_active);
    assert_eq!(after_active, h.clock.now());
    drop(live.stream);
}
