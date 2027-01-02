use std::time::{Duration, Instant};

use pasokon::backend::lume::download::{FetchError, fetch};
use tempfile::tempdir;
use tokio_util::sync::CancellationToken;

use crate::support::*;

const LAYER: &[u8] = b"a layer large enough to cut some bytes off and resume again";

#[tokio::test]
async fn token_401_once_fetches_a_new_token() {
    for status in [401_u16, 403_u16] {
        let hex = sha256_hex(LAYER);
        let sample = Sample::simple(&[LAYER]);
        let (backend, server) = start_backend(sample.clone()).await;
        backend.push_layer(&hex, Action::Status(status));
        let source = backend.source(server.port);
        let home = tempdir().expect("temp home");
        fetch(home.path(), &source, CancellationToken::new(), no_progress)
            .await
            .expect("fetch");
        let requests = server.requests();
        let tokens: Vec<_> = requests
            .iter()
            .filter(|request| request.path == "/token")
            .collect();
        assert_eq!(tokens.len(), 2);
        assert!(
            tokens
                .iter()
                .all(|request| request.authorization().is_none())
        );
        let blobs = blob_requests(&server, &hex);
        assert_eq!(blobs.len(), 2);
        let first = blobs[0].authorization().expect("first auth");
        let second = blobs[1].authorization().expect("second auth");
        assert_ne!(first, second);
        let target = layer_path(home.path(), &sample, &hex);
        assert_eq!(std::fs::read(&target).expect("layer"), LAYER);
    }
}

#[tokio::test]
async fn token_always_rejected_is_unreachable() {
    let sample = Sample::single();
    let (backend, server) = start_backend(sample).await;
    backend.with_state(|state| state.reject_all_auth = true);
    let mut source = backend.source(server.port);
    source.limits.stall = Duration::from_millis(90);
    source.limits.retries = [Duration::from_millis(5); 5];
    let home = tempdir().expect("temp home");
    let started = Instant::now();
    let result = fetch(home.path(), &source, CancellationToken::new(), no_progress).await;
    assert!(matches!(result, Err(FetchError::Unreachable)), "{result:?}");
    assert!(started.elapsed() < Duration::from_millis(900));
    let tokens = server
        .requests()
        .into_iter()
        .filter(|request| request.path == "/token")
        .count();
    assert!(tokens >= 2);
}

#[tokio::test]
async fn missing_expires_in_keeps_the_token() {
    let sample = Sample::single();
    let (backend, server) = start_backend(sample).await;
    backend.with_state(|state| state.token_expires_in = None);
    let source = backend.source(server.port);
    let home = tempdir().expect("temp home");
    fetch(home.path(), &source, CancellationToken::new(), no_progress)
        .await
        .expect("fetch");
    let tokens = server
        .requests()
        .into_iter()
        .filter(|request| request.path == "/token")
        .count();
    assert_eq!(tokens, 1);
}

#[tokio::test]
async fn expired_token_is_fetched_again() {
    let sample = Sample::single();
    let (backend, server) = start_backend(sample).await;
    backend.with_state(|state| state.token_expires_in = Some(1));
    let source = backend.source(server.port);
    let home = tempdir().expect("temp home");
    fetch(home.path(), &source, CancellationToken::new(), no_progress)
        .await
        .expect("fetch");
    let tokens = server
        .requests()
        .into_iter()
        .filter(|request| request.path == "/token")
        .count();
    assert!(tokens >= 2);
}

#[tokio::test]
async fn redirect_to_another_port_gets_no_authorization() {
    let hex = sha256_hex(LAYER);
    let data = LAYER.to_vec();
    let other = TestServer::start(move |request| range_normal(request, &data)).await;
    let sample = Sample::simple(&[LAYER]);
    let (backend, server) = start_backend(sample).await;
    let location = format!("http://127.0.0.1:{}/elsewhere", other.port);
    backend.push_layer(&hex, Action::Redirect(location));
    let source = backend.source(server.port);
    let home = tempdir().expect("temp home");
    fetch(home.path(), &source, CancellationToken::new(), no_progress)
        .await
        .expect("fetch");
    let first_blob = &blob_requests(&server, &hex)[0];
    assert!(first_blob.authorization().is_some());
    let followed = other.requests();
    assert_eq!(followed.len(), 1);
    assert!(followed[0].authorization().is_none());
}

#[tokio::test]
async fn fourth_redirect_is_unreachable() {
    let hex = sha256_hex(LAYER);
    let sample = Sample::simple(&[LAYER]);
    let backend = Backend::new(sample);
    let server = {
        let backend = backend.clone();
        TestServer::start(move |request| {
            if request.path.contains("/blobs/sha256:") {
                return Reply::redirect("/r1");
            }
            match request.path.as_str() {
                "/r1" => Reply::redirect("/r2"),
                "/r2" => Reply::redirect("/r3"),
                "/r3" => Reply::redirect("/r4"),
                "/r4" => Reply::full(200, b"should not arrive"),
                _ => backend.handle(request),
            }
        })
        .await
    };
    let mut source = backend.source(server.port);
    source.limits.stall = Duration::from_millis(120);
    source.limits.retries = [Duration::from_millis(5); 5];
    let home = tempdir().expect("temp home");
    let started = Instant::now();
    let result = fetch(home.path(), &source, CancellationToken::new(), no_progress).await;
    assert!(matches!(result, Err(FetchError::Unreachable)));
    assert!(started.elapsed() < Duration::from_millis(900));
    assert!(
        server
            .requests()
            .iter()
            .all(|request| request.path != "/r4")
    );
    assert!(!blob_requests(&server, &hex).is_empty());
}

#[tokio::test]
async fn plain_http_outside_loopback_is_refused() {
    let sample = Sample::single();
    let (backend, server) = start_backend(sample).await;
    for (allow, host) in [(true, "localhost"), (false, "127.0.0.1")] {
        let mut source = backend.source(server.port);
        source.allow_plain_http = allow;
        source.registry = format!("http://{host}:{}", server.port);
        source.limits.stall = Duration::from_millis(80);
        source.limits.retries = [Duration::from_millis(5); 5];
        let home = tempdir().expect("temp home");
        let started = Instant::now();
        let result = fetch(home.path(), &source, CancellationToken::new(), no_progress).await;
        assert!(matches!(result, Err(FetchError::Unreachable)));
        assert!(started.elapsed() < Duration::from_millis(800));
    }
    assert!(server.requests().is_empty());
}

#[tokio::test]
async fn retry_waits_grow_and_a_new_byte_resets_them() {
    let hex = sha256_hex(LAYER);
    let sample = Sample::simple(&[LAYER]);
    let (backend, server) = start_backend(sample.clone()).await;
    backend.push_layer(&hex, Action::Status(500));
    backend.push_layer(&hex, Action::Status(500));
    backend.push_layer(&hex, Action::CutAfter(10));
    let mut source = backend.source(server.port);
    source.limits.retries = [
        Duration::from_millis(50),
        Duration::from_millis(400),
        Duration::from_millis(400),
        Duration::from_millis(400),
        Duration::from_millis(400),
    ];
    let home = tempdir().expect("temp home");
    fetch(home.path(), &source, CancellationToken::new(), no_progress)
        .await
        .expect("fetch");
    let requests = blob_requests(&server, &hex);
    assert_eq!(requests.len(), 4);
    let first_gap = requests[1].at.duration_since(requests[0].at);
    let second_gap = requests[2].at.duration_since(requests[1].at);
    let third_gap = requests[3].at.duration_since(requests[2].at);
    assert!(first_gap >= Duration::from_millis(40));
    assert!(second_gap >= Duration::from_millis(300));
    assert!(third_gap < Duration::from_millis(300));
    let target = layer_path(home.path(), &sample, &hex);
    assert_eq!(std::fs::read(&target).expect("layer"), LAYER);
}

#[tokio::test]
async fn no_byte_limit_with_shortened_times() {
    let hex = sha256_hex(LAYER);
    let sample = Sample::simple(&[LAYER]);
    let (backend, server) = start_backend(sample).await;
    backend.push_layer(&hex, Action::Hold);
    let mut source = backend.source(server.port);
    source.limits.idle = Duration::from_millis(30);
    source.limits.stall = Duration::from_millis(120);
    source.limits.retries = [Duration::from_millis(5); 5];
    let home = tempdir().expect("temp home");
    let started = Instant::now();
    let result = fetch(home.path(), &source, CancellationToken::new(), no_progress).await;
    assert!(matches!(result, Err(FetchError::Unreachable)), "{result:?}");
    assert!(started.elapsed() < Duration::from_millis(900));
    assert!(!blob_requests(&server, &hex).is_empty());
}
