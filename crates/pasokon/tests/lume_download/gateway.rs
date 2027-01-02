use std::os::unix::fs::PermissionsExt;

use pasokon::backend::lume::download::{FetchError, fetch};
use tempfile::tempdir;
use tokio_util::sync::CancellationToken;

use crate::support::*;

fn mode(path: &std::path::Path) -> u32 {
    std::fs::symlink_metadata(path)
        .expect("metadata")
        .permissions()
        .mode()
        & 0o777
}

#[tokio::test]
async fn good_gateway_is_written_and_package_deleted() {
    let sample = Sample::single();
    let package_hex = sha256_hex(&sample.package);
    let (backend, server) = start_backend(sample.clone()).await;
    let source = backend.source(server.port);
    let home = tempdir().expect("temp home");
    fetch(home.path(), &source, CancellationToken::new(), no_progress)
        .await
        .expect("fetch");
    let target = gateway_path(home.path());
    assert_eq!(std::fs::read(&target).expect("gateway"), sample.gateway);
    assert_eq!(mode(&target), 0o755);
    assert_eq!(package_requests(&server).len(), 1);
    assert!(!part_path(home.path(), &package_hex).exists());
    let names: Vec<String> = std::fs::read_dir(home.path().join("bin"))
        .expect("bin")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(names, vec!["cua-netgw".to_string()]);
}

#[tokio::test]
async fn wrong_gateway_size_is_corrupt() {
    for delta in [-1_i64, 1_i64] {
        let sample = Sample::single();
        let package_hex = sha256_hex(&sample.package);
        let (backend, server) = start_backend(sample.clone()).await;
        let mut source = backend.source(server.port);
        let size = sample.gateway.len() as i64 + delta;
        source.gateway_size = size as u64;
        let home = tempdir().expect("temp home");
        let result = fetch(home.path(), &source, CancellationToken::new(), no_progress).await;
        assert!(matches!(result, Err(FetchError::Corrupt)));
        assert!(!gateway_path(home.path()).exists());
        assert!(part_path(home.path(), &package_hex).exists());
        let bin = home.path().join("bin");
        if bin.exists() {
            assert_eq!(std::fs::read_dir(&bin).expect("bin").count(), 0);
        }
    }
}

#[tokio::test]
async fn wrong_gateway_hash_is_corrupt() {
    let sample = Sample::single();
    let package_hex = sha256_hex(&sample.package);
    let (backend, server) = start_backend(sample.clone()).await;
    let mut source = backend.source(server.port);
    source.gateway_sha256 = "0".repeat(64);
    let home = tempdir().expect("temp home");
    let result = fetch(home.path(), &source, CancellationToken::new(), no_progress).await;
    assert!(matches!(result, Err(FetchError::Corrupt)));
    assert!(!gateway_path(home.path()).exists());
    assert!(part_path(home.path(), &package_hex).exists());
    let bin = home.path().join("bin");
    if bin.exists() {
        assert_eq!(std::fs::read_dir(&bin).expect("bin").count(), 0);
    }
}

#[tokio::test]
async fn missing_gateway_member_is_corrupt() {
    let gateway = b"expected-gateway".to_vec();
    let package = zip_store(&[("other/file.txt", b"not it")]);
    let sample = Sample::single().with_package(package, gateway);
    let (backend, server) = start_backend(sample.clone()).await;
    let source = backend.source(server.port);
    let home = tempdir().expect("temp home");
    let result = fetch(home.path(), &source, CancellationToken::new(), no_progress).await;
    assert!(matches!(result, Err(FetchError::Corrupt)));
    assert!(!gateway_path(home.path()).exists());
    assert_eq!(
        std::fs::read_dir(home.path().join("bin"))
            .expect("bin")
            .count(),
        0
    );
}

#[tokio::test]
async fn old_gateway_is_replaced() {
    let sample = Sample::single();
    let (backend, server) = start_backend(sample.clone()).await;
    let source = backend.source(server.port);
    let home = tempdir().expect("temp home");
    let target = gateway_path(home.path());
    std::fs::create_dir_all(target.parent().expect("bin")).expect("bin");
    std::fs::write(&target, b"an old broken gateway").expect("old gateway");
    fetch(home.path(), &source, CancellationToken::new(), no_progress)
        .await
        .expect("fetch");
    assert_eq!(std::fs::read(&target).expect("gateway"), sample.gateway);
    assert_eq!(mode(&target), 0o755);
    assert_eq!(package_requests(&server).len(), 1);
}

#[tokio::test]
async fn right_gateway_is_kept_without_the_package() {
    let sample = Sample::single();
    let (backend, server) = start_backend(sample.clone()).await;
    let source = backend.source(server.port);
    let home = tempdir().expect("temp home");
    let target = gateway_path(home.path());
    std::fs::create_dir_all(target.parent().expect("bin")).expect("bin");
    std::fs::write(&target, &sample.gateway).expect("gateway");
    fetch(home.path(), &source, CancellationToken::new(), no_progress)
        .await
        .expect("fetch");
    assert_eq!(std::fs::read(&target).expect("gateway"), sample.gateway);
    assert!(package_requests(&server).is_empty());
}
