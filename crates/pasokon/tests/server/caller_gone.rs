use std::sync::Arc;
use std::time::Duration;

use pasokon::backend::fake::{FakeBackend, Op};
use pasokon_core::Owner;

use super::gated::GatedBackend;
use super::http;
use super::support::{Harness, limits, make_space, start_with_backend, wait_for};

async fn gated_harness() -> (Harness, GatedBackend) {
    let fake = FakeBackend::new(65_536, 0);
    let backend = GatedBackend::new(fake);
    let harness = start_with_backend(Arc::new(backend.clone()), limits(5)).await;
    (harness, backend)
}

fn space_view(
    hub: &pasokon::daemon::Hub,
    id: pasokon_core::SpaceId,
) -> Option<pasokon::daemon::SpaceView> {
    hub.snapshot()
        .spaces
        .into_iter()
        .find(|space| space.id == id)
}

#[tokio::test]
async fn a_dropped_create_request_still_creates_the_space() {
    let (harness, backend) = gated_harness().await;
    let gate = backend.gate_next(Op::List);
    let body = br#"{"name":"Dropped","workspace":null}"#;
    let bytes = http::encode("POST", "/v1/operator/spaces", &harness.op_headers(), body);
    let stream = http::open_and_send(harness.port(), &bytes).await;
    gate.wait_entered().await;
    drop(stream);
    gate.release();
    wait_for(
        || async {
            harness
                .hub
                .snapshot()
                .spaces
                .into_iter()
                .find(|space| space.name == "Dropped")
        },
        Duration::from_secs(5),
    )
    .await;
}

#[tokio::test]
async fn a_dropped_take_request_still_takes_and_starts() {
    let (harness, backend) = gated_harness().await;
    let id = make_space(&harness, "Take").await;
    harness
        .hub
        .pause(id, false)
        .await
        .expect("pause starts")
        .wait()
        .await
        .expect("pause finishes");
    let gate = backend.gate_next(Op::List);
    let bytes = http::encode(
        "POST",
        &format!("/v1/operator/spaces/{id}/take"),
        &harness.op_headers(),
        b"{}",
    );
    let stream = http::open_and_send(harness.port(), &bytes).await;
    gate.wait_entered().await;
    drop(stream);
    gate.release();
    wait_for(
        || async {
            let space = space_view(&harness.hub, id)?;
            (space.lease.owner == Owner::Human
                && space.status == pasokon::daemon::SpaceStatus::Running)
                .then_some(())
        },
        Duration::from_secs(5),
    )
    .await;
}

#[tokio::test]
async fn a_dropped_delete_request_still_deletes_the_space() {
    let (harness, backend) = gated_harness().await;
    let id = make_space(&harness, "Delete").await;
    let gate = backend.gate_next(Op::Delete);
    let bytes = http::encode(
        "POST",
        &format!("/v1/operator/spaces/{id}/run"),
        &harness.op_headers(),
        br#"{"op":"delete"}"#,
    );
    let stream = http::open_and_send(harness.port(), &bytes).await;
    gate.wait_entered().await;
    drop(stream);
    gate.release();
    wait_for(
        || async { space_view(&harness.hub, id).is_none().then_some(()) },
        Duration::from_secs(5),
    )
    .await;
}
