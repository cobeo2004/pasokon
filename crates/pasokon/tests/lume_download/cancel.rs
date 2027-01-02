use std::time::{Duration, Instant};

use pasokon::backend::lume::download::{FetchError, fetch};
use tempfile::tempdir;
use tokio_util::sync::CancellationToken;

use crate::support::*;

const LAYER: &[u8] = b"a layer that can be cancelled in the middle and resumed later";

#[tokio::test]
async fn cancel_during_manifest_manifest_is_cancelled() {
    let sample = Sample::single();
    let (backend, server) = start_backend(sample).await;
    backend.push_manifest(Action::Hold);
    let source = backend.source(server.port);
    let home = tempdir().expect("temp home");
    let home_path = home.path().to_path_buf();
    let token = CancellationToken::new();
    let fetch_token = token.clone();
    let task = tokio::spawn(async move { fetch(&home_path, &source, fetch_token, |_| {}).await });
    wait_until(|| !manifest_requests(&server).is_empty()).await;
    let started = Instant::now();
    token.cancel();
    let joined = tokio::time::timeout(Duration::from_secs(2), task)
        .await
        .expect("cancel within 2s")
        .expect("join");
    assert!(matches!(joined, Err(FetchError::Cancelled)));
    assert!(started.elapsed() < Duration::from_secs(2));
    assert!(!manifest_path(home.path()).exists());
}

#[tokio::test]
async fn cancel_during_token_returns_cancelled() {
    let sample = Sample::single();
    let (backend, server) = start_backend(sample).await;
    backend.with_state(|state| state.hold_token = true);
    let source = backend.source(server.port);
    let home = tempdir().expect("temp home");
    let home_path = home.path().to_path_buf();
    let token = CancellationToken::new();
    let fetch_token = token.clone();
    let task = tokio::spawn(async move { fetch(&home_path, &source, fetch_token, |_| {}).await });
    wait_until(|| server.count_path("/token") >= 1).await;
    let started = Instant::now();
    token.cancel();
    let joined = tokio::time::timeout(Duration::from_secs(2), task)
        .await
        .expect("cancel within 2s")
        .expect("join");
    assert!(matches!(joined, Err(FetchError::Cancelled)));
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[tokio::test]
async fn cancel_during_layer_keeps_part_and_resumes() {
    let hex = sha256_hex(LAYER);
    let sample = Sample::simple(&[LAYER]);
    let (backend, server) = start_backend(sample.clone()).await;
    backend.push_layer(&hex, Action::HoldAfter(10));
    let source = backend.source(server.port);
    let home = tempdir().expect("temp home");
    let part = part_path(home.path(), &hex);
    let home_path = home.path().to_path_buf();
    let token = CancellationToken::new();
    let fetch_token = token.clone();
    let task = tokio::spawn(async move { fetch(&home_path, &source, fetch_token, |_| {}).await });
    let part_for_wait = part.clone();
    wait_until(|| {
        std::fs::metadata(&part_for_wait)
            .map(|meta| meta.len() >= 10)
            .unwrap_or(false)
    })
    .await;
    let started = Instant::now();
    token.cancel();
    let joined = tokio::time::timeout(Duration::from_secs(2), task)
        .await
        .expect("cancel within 2s")
        .expect("join");
    assert!(matches!(joined, Err(FetchError::Cancelled)));
    assert!(started.elapsed() < Duration::from_secs(2));
    let kept = std::fs::metadata(&part).expect("part kept").len();
    assert!(kept >= 10 && kept < LAYER.len() as u64);
    assert!(!layer_path(home.path(), &sample, &hex).exists());
    let source2 = backend.source(server.port);
    fetch(home.path(), &source2, CancellationToken::new(), no_progress)
        .await
        .expect("resumed fetch");
    let requests = blob_requests(&server, &hex);
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].range_start(), Some(0));
    assert_eq!(requests[1].range_start(), Some(kept));
    let target = layer_path(home.path(), &sample, &hex);
    assert_eq!(std::fs::read(&target).expect("layer"), LAYER);
    assert!(!part.exists());
}

#[tokio::test]
async fn cancel_during_package_keeps_part_and_skips_finished_layers() {
    let hex = sha256_hex(LAYER);
    let sample = Sample::simple(&[LAYER]);
    let (backend, server) = start_backend(sample.clone()).await;
    let package_hex = sha256_hex(&sample.package);
    backend.push_package(Action::HoldAfter(10));
    let source = backend.source(server.port);
    let home = tempdir().expect("temp home");
    let part = part_path(home.path(), &package_hex);
    let layer_target = layer_path(home.path(), &sample, &hex);
    let home_path = home.path().to_path_buf();
    let token = CancellationToken::new();
    let fetch_token = token.clone();
    let task = tokio::spawn(async move { fetch(&home_path, &source, fetch_token, |_| {}).await });
    let part_for_wait = part.clone();
    let target_for_wait = layer_target.clone();
    wait_until(|| {
        target_for_wait.exists()
            && std::fs::metadata(&part_for_wait)
                .map(|meta| meta.len() >= 10)
                .unwrap_or(false)
    })
    .await;
    let started = Instant::now();
    token.cancel();
    let joined = tokio::time::timeout(Duration::from_secs(2), task)
        .await
        .expect("cancel within 2s")
        .expect("join");
    assert!(matches!(joined, Err(FetchError::Cancelled)));
    assert!(started.elapsed() < Duration::from_secs(2));
    assert!(!gateway_path(home.path()).exists());
    let kept = std::fs::metadata(&part).expect("package part").len();
    assert!(kept >= 10 && kept < sample.package.len() as u64);
    assert_eq!(blob_requests(&server, &hex).len(), 1);
    let source2 = backend.source(server.port);
    fetch(home.path(), &source2, CancellationToken::new(), no_progress)
        .await
        .expect("resumed fetch");
    assert_eq!(blob_requests(&server, &hex).len(), 1);
    let packages = package_requests(&server);
    assert_eq!(packages.len(), 2);
    assert_eq!(packages[0].range_start(), Some(0));
    assert_eq!(packages[1].range_start(), Some(kept));
    assert_eq!(
        std::fs::read(gateway_path(home.path())).expect("gateway"),
        sample.gateway
    );
    assert!(!part.exists());
}

#[tokio::test]
async fn precancelled_fetch_does_nothing() {
    let sample = Sample::single();
    let (backend, server) = start_backend(sample).await;
    let source = backend.source(server.port);
    let home = tempdir().expect("temp home");
    let token = CancellationToken::new();
    token.cancel();
    let result = fetch(home.path(), &source, token, no_progress).await;
    assert!(matches!(result, Err(FetchError::Cancelled)));
    assert!(server.requests().is_empty());
}

#[tokio::test]
async fn dropped_future_makes_no_more_requests() {
    let hex = sha256_hex(LAYER);
    let sample = Sample::simple(&[LAYER]);
    let (backend, server) = start_backend(sample.clone()).await;
    backend.push_layer(&hex, Action::HoldAfter(10));
    let source = backend.source(server.port);
    let home = tempdir().expect("temp home");
    let part = part_path(home.path(), &hex);
    let target = layer_path(home.path(), &sample, &hex);
    let mut future = Box::pin(fetch(
        home.path(),
        &source,
        CancellationToken::new(),
        |_| {},
    ));
    let part_for_wait = part.clone();
    tokio::select! {
        result = future.as_mut() => panic!("fetch finished early: {result:?}"),
        _ = wait_until(|| {
            std::fs::metadata(&part_for_wait)
                .map(|meta| meta.len() >= 10)
                .unwrap_or(false)
        }) => {}
    }
    drop(future);
    let requests = server.requests().len();
    let size = std::fs::metadata(&part).expect("part").len();
    assert!(size >= 10 && size < LAYER.len() as u64);
    assert!(!target.exists());
    tokio::time::sleep(Duration::from_millis(250)).await;
    assert_eq!(server.requests().len(), requests);
    assert_eq!(std::fs::metadata(&part).expect("part").len(), size);
}
