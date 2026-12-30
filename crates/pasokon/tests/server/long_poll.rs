use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use pasokon::backend::SpaceBackend;
use pasokon_core::Limits;

use super::http;
use super::support::{assert_json, make_space};

#[tokio::test]
async fn different_or_missing_after_answers_at_once() {
    let harness = super::support::start().await;
    let headers = harness.op_headers();
    let current = harness.hub.version();

    for target in [
        "/v1/operator/snapshot".to_string(),
        format!(
            "/v1/operator/snapshot?after={}&waitMs=5000",
            current.saturating_add(1)
        ),
    ] {
        let started = Instant::now();
        let response = http::request(harness.port(), "GET", &target, &headers, b"").await;
        assert_eq!(response.status, 200, "body: {}", response.text());
        assert!(
            started.elapsed() < Duration::from_millis(500),
            "target {target} waited {:?}",
            started.elapsed()
        );
        assert_eq!(response.json()["version"], current);
    }
}

#[tokio::test]
async fn same_after_waits_until_the_time_limit() {
    let harness = super::support::start().await;
    let headers = harness.op_headers();
    let current = harness.hub.version();
    let target = format!("/v1/operator/snapshot?after={current}&waitMs=150");
    let started = Instant::now();
    let response = http::request(harness.port(), "GET", &target, &headers, b"").await;
    let elapsed = started.elapsed();
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert!(elapsed >= Duration::from_millis(100), "elapsed {elapsed:?}");
    assert!(elapsed < Duration::from_secs(2), "elapsed {elapsed:?}");
    assert_eq!(response.json()["version"], current);
}

#[tokio::test]
async fn same_after_answers_on_a_change() {
    let harness = super::support::start().await;
    let headers = harness.op_headers();
    let current = harness.hub.version();
    let port = harness.port();
    let target = format!("/v1/operator/snapshot?after={current}&waitMs=5000");
    let waiter =
        tokio::spawn(async move { http::request(port, "GET", &target, &headers, b"").await });
    tokio::time::sleep(Duration::from_millis(100)).await;
    let put = harness
        .op("PUT", "/v1/operator/settings", r#"{"maxRunning":4}"#)
        .await;
    assert_eq!(put.status, 200);
    let response = tokio::time::timeout(Duration::from_secs(2), waiter)
        .await
        .expect("long poll answers on a change")
        .expect("client task");
    assert_eq!(response.status, 200);
    let body = response.json();
    assert!(
        body["version"].as_u64().expect("version number") > current,
        "version must rise"
    );
    assert_eq!(body["snapshot"]["maxRunning"], 4);
}

#[tokio::test]
async fn same_after_answers_at_once_on_shutdown() {
    let harness = super::support::start().await;
    let headers = harness.op_headers();
    let current = harness.hub.version();
    let port = harness.port();
    let target = format!("/v1/operator/snapshot?after={current}&waitMs=5000");
    let waiter =
        tokio::spawn(async move { http::request(port, "GET", &target, &headers, b"").await });
    tokio::time::sleep(Duration::from_millis(100)).await;
    let started = Instant::now();
    harness.server.stop();
    let response = tokio::time::timeout(Duration::from_secs(2), waiter)
        .await
        .expect("long poll answers on shutdown")
        .expect("client task");
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "shutdown took {:?}",
        started.elapsed()
    );
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert_eq!(response.json()["version"], current);
    assert_json(
        &response,
        200,
        &serde_json::json!({
            "version": current,
            "snapshot": {
                "spaces": [],
                "orphans": [],
                "running": 0,
                "maxRunning": 5,
                "backendError": null,
                "stateSetAside": false
            }
        }),
    );
}

#[tokio::test]
async fn a_reported_version_is_never_newer_than_its_snapshot() {
    let (harness, fake) = super::support::start_fake().await;
    let id = make_space(&harness, "Missing").await;
    let _ = fake.delete(id).await;
    harness.hub.refresh().await;
    let headers = harness.op_headers();
    let base = harness.hub.version();
    let stop = Arc::new(AtomicBool::new(false));
    let updater = {
        let hub = harness.hub.clone();
        let stop = Arc::clone(&stop);
        std::thread::spawn(move || {
            let mut step = 0u64;
            while !stop.load(Ordering::Relaxed) && step < 12_000 {
                let limits = Limits {
                    memory_mb: 4_096 + step,
                    ..Limits::default()
                };
                if hub.set_limits(limits).is_err() {
                    break;
                }
                step += 1;
            }
        })
    };
    let port = harness.port();
    for _ in 0..1_500 {
        let response = http::request(port, "GET", "/v1/operator/snapshot", &headers, b"").await;
        assert_eq!(response.status, 200);
        let body = response.json();
        let version = body["version"].as_u64().expect("version");
        let memory = body["snapshot"]["spaces"][0]["memoryMb"]
            .as_u64()
            .expect("memoryMb");
        let expected = if version <= base {
            2_048
        } else {
            4_095 + (version - base)
        };
        assert!(
            memory >= expected,
            "version {version} returned snapshot memory {memory} older than {expected}"
        );
    }
    stop.store(true, Ordering::Relaxed);
    let _ = updater.join();
}
