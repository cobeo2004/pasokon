use std::time::{Duration, Instant};

use pasokon::daemon::SpaceStatus;
use pasokon_core::Limits;
use serde_json::json;

use super::support::calls::connects;
use super::support::epoch::{HUMAN, call_tool, space_epoch};
use super::support::{Harness, assert_json, error_body};

#[tokio::test]
async fn equal_epoch_runs_and_a_stale_epoch_never_reaches_the_desktop() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    let epoch = space_epoch(&harness, id).await;
    assert_eq!(epoch, 1);

    let response = call_tool(
        &harness,
        "click",
        id,
        Some(json!(epoch)),
        json!({"x": 10, "y": 20}),
    )
    .await;
    assert_json(&response, 200, &json!({"result": {}}));
    assert!(
        harness
            .observed_pointer()
            .iter()
            .any(|item| item.contains("Click("))
    );

    let taken = harness.hub.take(id).await.expect("take");
    harness
        .hub
        .hand_back(id, taken.epoch, None)
        .expect("hand back");
    assert_eq!(space_epoch(&harness, id).await, 3);

    let before_connects = connects(&harness, id);
    let before_pointer = harness.observed_pointer().len();
    let started = Instant::now();
    let response = call_tool(
        &harness,
        "click",
        id,
        Some(json!(epoch)),
        json!({"x": 30, "y": 40}),
    )
    .await;
    assert_json(&response, 409, &error_body("human_in_control", HUMAN));
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "refusal took {:?}",
        started.elapsed()
    );
    assert_eq!(connects(&harness, id), before_connects);
    assert_eq!(harness.observed_pointer().len(), before_pointer);

    let response = call_tool(
        &harness,
        "click",
        id,
        Some(json!(3)),
        json!({"x": 50, "y": 60}),
    )
    .await;
    assert_json(&response, 200, &json!({"result": {}}));
}

#[tokio::test]
async fn person_in_control_is_refused_at_once_but_no_epoch_still_waits() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    harness.hub.take(id).await.expect("take");

    let started = Instant::now();
    let response = call_tool(
        &harness,
        "click",
        id,
        Some(json!(1)),
        json!({"x": 1, "y": 2}),
    )
    .await;
    assert_json(&response, 409, &error_body("human_in_control", HUMAN));
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "refusal took {:?}",
        started.elapsed()
    );
    let response = call_tool(
        &harness,
        "click",
        id,
        Some(json!(2)),
        json!({"x": 1, "y": 2}),
    )
    .await;
    assert_json(&response, 409, &error_body("human_in_control", HUMAN));
    assert!(harness.observed_pointer().is_empty());

    harness
        .hub
        .set_limits(Limits {
            human_wait_s: 1,
            ..Limits::default()
        })
        .expect("set limits");
    let started = Instant::now();
    let response = call_tool(&harness, "get_screen_size", id, None, json!({})).await;
    assert_json(&response, 409, &error_body("human_in_control", HUMAN));
    let elapsed = started.elapsed();
    assert!(
        elapsed >= Duration::from_millis(900) && elapsed < Duration::from_secs(5),
        "without an epoch the wait changed: {elapsed:?}"
    );
}

#[tokio::test]
async fn paused_space_with_a_wrong_epoch_is_not_started() {
    let harness = super::support::start().await;
    let id = harness.create_space("Desk").await;
    harness
        .hub
        .pause(id, false)
        .await
        .expect("pause starts")
        .wait()
        .await
        .expect("pause finishes");
    let starts = |harness: &Harness| {
        harness
            .fake
            .calls()
            .iter()
            .filter(|(op, space)| *op == pasokon::backend::fake::Op::Start && *space == Some(id))
            .count()
    };
    let before = starts(&harness);

    let response = call_tool(
        &harness,
        "click",
        id,
        Some(json!(99)),
        json!({"x": 1, "y": 2}),
    )
    .await;
    assert_json(&response, 409, &error_body("human_in_control", HUMAN));
    assert_eq!(starts(&harness), before, "a wrong epoch started the Space");
    let view = harness
        .hub
        .snapshot()
        .spaces
        .into_iter()
        .find(|space| space.id == id)
        .expect("space");
    assert_eq!(view.status, SpaceStatus::Paused { by_person: false });
    assert!(harness.observed_pointer().is_empty());

    let response = call_tool(&harness, "get_screen_size", id, Some(json!(1)), json!({})).await;
    assert_eq!(response.status, 200, "body: {}", response.text());
}
