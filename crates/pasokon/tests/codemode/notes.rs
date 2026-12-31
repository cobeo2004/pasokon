use pasokon_core::Private;
use serde_json::json;

use super::support::desk;

const SECRET: &str = "SECRET-WAITING-NOTE";

async fn leave_note(desk: &super::support::Desk, note: &str) {
    let taken = desk.h.hub.take(desk.id).await.expect("take");
    desk.h
        .hub
        .hand_back(desk.id, taken.epoch, Some(Private::new(note)))
        .expect("hand back");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn waiting_note_is_reported_without_its_text_for_ok_and_failed_reports() {
    let desk = desk().await;
    leave_note(&desk, SECRET).await;

    let value = desk.json("return 1;", 5).await;
    assert_eq!(value["ok"], json!(true), "{value}");
    assert_eq!(value["result"], json!(1), "{value}");
    assert_eq!(value["noteWaiting"], json!(true), "{value}");
    let text = serde_json::to_string(&value).expect("report JSON");
    assert!(!text.contains(SECRET), "note text leaked: {text}");

    let value = desk.json("throw new Error('boom');", 5).await;
    assert_eq!(value["ok"], json!(false), "{value}");
    assert_eq!(value["error"]["code"], json!("script_error"), "{value}");
    assert_eq!(value["noteWaiting"], json!(true), "{value}");
    let text = serde_json::to_string(&value).expect("report JSON");
    assert!(!text.contains(SECRET), "note text leaked: {text}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn takeover_status_returns_the_note_and_clears_the_waiting_key() {
    let first = desk().await;
    leave_note(&first, SECRET).await;
    let value = first
        .json(
            "const answer = await pasokon.takeoverStatus({ waitSeconds: 0 }); return answer;",
            5,
        )
        .await;
    assert_eq!(value["ok"], json!(true), "{value}");
    assert_eq!(value["result"]["notes"], json!([SECRET]), "{value}");
    assert!(
        value.get("noteWaiting").is_none(),
        "noteWaiting remained: {value}"
    );

    let desk2 = desk().await;
    leave_note(&desk2, SECRET).await;
    let value = desk2
        .json(
            "const answer = await pasokon.takeoverStatus({ waitSeconds: 0 }); return answer.state;",
            5,
        )
        .await;
    assert_eq!(value["ok"], json!(true), "{value}");
    assert_eq!(value["result"], json!("agent_in_control"), "{value}");
    assert!(value.get("noteWaiting").is_none(), "{value}");
    let text = serde_json::to_string(&value).expect("report JSON");
    assert!(!text.contains(SECRET), "note text leaked: {text}");
}
