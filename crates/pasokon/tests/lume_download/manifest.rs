use pasokon::backend::lume::download::{FetchError, Source, fetch, is_complete, pins};
use tempfile::tempdir;
use tokio_util::sync::CancellationToken;

use crate::support::*;

async fn manifest_case(manifest: Vec<u8>) {
    let sample = Sample::single().with_manifest(manifest);
    let backend = Backend::new(sample);
    let server = {
        let backend = backend.clone();
        TestServer::start(move |request| backend.handle(request)).await
    };
    let source = backend.source(server.port);
    let home = tempdir().expect("temp home");
    let result = fetch(home.path(), &source, CancellationToken::new(), no_progress).await;
    assert!(matches!(result, Err(FetchError::Corrupt)));
    assert!(
        server
            .requests()
            .iter()
            .all(|request| !request.path.contains("/blobs/"))
    );
    assert!(!manifest_path(home.path()).exists());
}

#[tokio::test]
async fn saved_manifest_is_reused_and_hash_checked() {
    let sample = Sample::single();
    let backend = Backend::new(sample.clone());
    let server = {
        let backend = backend.clone();
        TestServer::start(move |request| backend.handle(request)).await
    };
    let source = backend.source(server.port);
    let home = tempdir().expect("temp home");
    fetch(home.path(), &source, CancellationToken::new(), no_progress)
        .await
        .expect("first fetch");
    assert_eq!(manifest_requests(&server).len(), 1);
    assert!(is_complete(home.path(), &source).expect("complete"));
    let before = server.requests().len();
    fetch(home.path(), &source, CancellationToken::new(), no_progress)
        .await
        .expect("second fetch");
    assert_eq!(server.requests().len(), before);
    assert_eq!(manifest_requests(&server).len(), 1);
    let saved = std::fs::read(manifest_path(home.path())).expect("saved manifest");
    assert_eq!(saved, sample.manifest);
    std::fs::write(manifest_path(home.path()), b"not the manifest").expect("tamper");
    fetch(home.path(), &source, CancellationToken::new(), no_progress)
        .await
        .expect("healed fetch");
    assert_eq!(manifest_requests(&server).len(), 2);
    assert_eq!(
        std::fs::read(manifest_path(home.path())).expect("healed manifest"),
        sample.manifest
    );
}

#[tokio::test]
async fn wrong_manifest_hash_is_corrupt() {
    let sample = Sample::single();
    let backend = Backend::new(sample);
    let server = {
        let backend = backend.clone();
        TestServer::start(move |request| backend.handle(request)).await
    };
    let mut source = backend.source(server.port);
    source.manifest_digest = format!("sha256:{}", "0".repeat(64));
    let home = tempdir().expect("temp home");
    let result = fetch(home.path(), &source, CancellationToken::new(), no_progress).await;
    assert!(matches!(result, Err(FetchError::Corrupt)));
    assert!(!manifest_path(home.path()).exists());
    assert!(
        server
            .requests()
            .iter()
            .all(|request| !request.path.contains("/blobs/"))
    );
}

#[tokio::test]
async fn too_big_manifest_is_corrupt() {
    let manifest = vec![b' '; pins::MAX_MANIFEST_BYTES + 1];
    let sample = Sample::single().with_manifest(manifest);
    let backend = Backend::new(sample);
    let server = {
        let backend = backend.clone();
        TestServer::start(move |request| backend.handle(request)).await
    };
    let source = backend.source(server.port);
    let home = tempdir().expect("temp home");
    let result = fetch(home.path(), &source, CancellationToken::new(), no_progress).await;
    assert!(matches!(result, Err(FetchError::Corrupt)));
    assert!(!manifest_path(home.path()).exists());
}

#[tokio::test]
async fn bad_digests_and_sizes_are_corrupt() {
    let hex = sha256_hex(b"layer");
    let cases: Vec<Vec<u8>> = vec![
        manifest_json(&[("short".to_string(), 4)]),
        manifest_json(&[("A".repeat(64), 4)]),
        manifest_json(&[(hex.clone(), 0)]),
        manifest_json(&[(hex.clone(), pins::MAX_LAYER_BYTES + 1)]),
        manifest_json(&[(hex.clone(), 4), (hex.clone(), 5)]),
        manifest_json(&vec![(hex.clone(), 4); pins::MAX_LAYERS + 1]),
        b"{\"layers\":[{\"digest\":5,\"size\":4}]}".to_vec(),
        b"not json".to_vec(),
    ];
    for manifest in cases {
        manifest_case(manifest).await;
    }
}

#[tokio::test]
async fn is_complete_uses_sizes_only() {
    let sample = Sample::single();
    let backend = Backend::new(sample.clone());
    let server = {
        let backend = backend.clone();
        TestServer::start(move |request| backend.handle(request)).await
    };
    let source = backend.source(server.port);
    let home = tempdir().expect("temp home");
    assert!(!is_complete(home.path(), &source).expect("empty"));
    fetch(home.path(), &source, CancellationToken::new(), no_progress)
        .await
        .expect("fetch");
    assert!(is_complete(home.path(), &source).expect("complete"));
    let layer_hex = sha256_hex(b"the one layer");
    let target = layer_path(home.path(), &sample, &layer_hex);
    std::fs::write(&target, vec![b'x'; sample.layers[&layer_hex].len()]).expect("corrupt layer");
    assert!(is_complete(home.path(), &source).expect("sizes still fit"));
    std::fs::write(gateway_path(home.path()), vec![b'x'; sample.gateway.len()])
        .expect("corrupt gateway");
    assert!(is_complete(home.path(), &source).expect("gateway size only"));
    std::fs::remove_file(&target).expect("remove layer");
    assert!(!is_complete(home.path(), &source).expect("missing layer"));
    fetch(home.path(), &source, CancellationToken::new(), no_progress)
        .await
        .expect("refetch missing");
    assert!(is_complete(home.path(), &source).expect("complete again"));
    std::fs::remove_file(manifest_path(home.path())).expect("remove manifest");
    assert!(!is_complete(home.path(), &source).expect("missing manifest"));
}

#[test]
fn pins_describe_the_real_cua_image() {
    let source = Source::cua();
    assert_eq!(source.registry, pins::IMAGE_REGISTRY);
    assert_eq!(source.repository, pins::IMAGE_REPOSITORY);
    assert_eq!(source.manifest_digest, pins::IMAGE_MANIFEST_DIGEST);
    assert_eq!(pins::IMAGE_LAYER_COUNT, 301);
    assert_eq!(pins::IMAGE_UNIQUE_COUNT, 67);
    assert_eq!(source.package_size, 63_567_030);
    assert_eq!(source.gateway_size, 20_961_392);
    assert_eq!(source.package_sha256.len(), 64);
    assert_eq!(source.gateway_sha256.len(), 64);
    assert!(!source.allow_plain_http);
    assert!(source.free_bytes.is_none());
}
