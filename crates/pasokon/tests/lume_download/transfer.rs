use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use pasokon::backend::lume::download::{FetchError, fetch};
use tempfile::tempdir;
use tokio_util::sync::CancellationToken;

use crate::support::*;

const DATA: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ!";
const LAYER: &[u8] = b"the layer bytes for a small download test with enough room to cut it";

async fn fetch_one(sample: Sample) -> (Sample, TestServer, tempfile::TempDir) {
    let (backend, server) = start_backend(sample.clone()).await;
    let source = backend.source(server.port);
    let home = tempdir().expect("temp home");
    fetch(home.path(), &source, CancellationToken::new(), no_progress)
        .await
        .expect("fetch");
    (sample, server, home)
}

#[tokio::test]
async fn same_digest_three_times_is_fetched_once() {
    let hex = sha256_hex(DATA);
    let blobs = BTreeMap::from([(hex.clone(), DATA.to_vec())]);
    let entries = vec![(hex.clone(), DATA.len() as u64); 3];
    let sample = Sample::from_entries(entries, blobs);
    let (sample, server, home) = fetch_one(sample).await;
    assert_eq!(blob_requests(&server, &hex).len(), 1);
    let target = layer_path(home.path(), &sample, &hex);
    assert_eq!(std::fs::read(&target).expect("layer"), DATA);
}

#[tokio::test]
async fn connection_cut_resumes_from_the_byte_it_had() {
    let hex = sha256_hex(LAYER);
    let sample = Sample::simple(&[LAYER]);
    let (backend, server) = start_backend(sample.clone()).await;
    for count in [10, 15, 25, 10] {
        backend.push_layer(&hex, Action::CutAfter(count));
    }
    let source = backend.source(server.port);
    let home = tempdir().expect("temp home");
    fetch(home.path(), &source, CancellationToken::new(), no_progress)
        .await
        .expect("resumed fetch");
    let requests = blob_requests(&server, &hex);
    assert_eq!(requests.len(), 5);
    let ranges: Vec<Option<u64>> = requests.iter().map(Request::range_start).collect();
    assert_eq!(
        ranges,
        vec![Some(0), Some(10), Some(25), Some(50), Some(60)]
    );
    let target = layer_path(home.path(), &sample, &hex);
    assert_eq!(std::fs::read(&target).expect("layer"), LAYER);
    assert!(!part_path(home.path(), &hex).exists());
}

#[tokio::test]
async fn server_ignoring_range_restarts_at_zero() {
    let hex = sha256_hex(LAYER);
    let sample = Sample::simple(&[LAYER]);
    let (backend, server) = start_backend(sample.clone()).await;
    backend.push_layer(&hex, Action::CutAfter(10));
    backend.push_layer(&hex, Action::IgnoreRange);
    let source = backend.source(server.port);
    let home = tempdir().expect("temp home");
    fetch(home.path(), &source, CancellationToken::new(), no_progress)
        .await
        .expect("fetch");
    let requests = blob_requests(&server, &hex);
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].range_start(), Some(0));
    assert_eq!(requests[1].range_start(), Some(10));
    let target = layer_path(home.path(), &sample, &hex);
    assert_eq!(std::fs::read(&target).expect("layer"), LAYER);
}

#[tokio::test]
async fn wrong_content_range_throws_the_part_away() {
    let hex = sha256_hex(LAYER);
    let sample = Sample::simple(&[LAYER]);
    let (backend, server) = start_backend(sample.clone()).await;
    backend.push_layer(&hex, Action::WrongRange);
    let source = backend.source(server.port);
    let home = tempdir().expect("temp home");
    std::fs::create_dir_all(home.path().join("lume-download")).expect("dirs");
    std::fs::write(part_path(home.path(), &hex), &LAYER[..20]).expect("partial part");
    fetch(home.path(), &source, CancellationToken::new(), no_progress)
        .await
        .expect("fetch");
    let requests = blob_requests(&server, &hex);
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].range_start(), Some(20));
    assert_eq!(requests[1].range_start(), Some(0));
    let target = layer_path(home.path(), &sample, &hex);
    assert_eq!(std::fs::read(&target).expect("layer"), LAYER);
}

#[tokio::test]
async fn too_many_bytes_throws_the_part_away() {
    let hex = sha256_hex(LAYER);
    let sample = Sample::simple(&[LAYER]);
    let (backend, server) = start_backend(sample.clone()).await;
    backend.push_layer(&hex, Action::TooMany(5));
    let source = backend.source(server.port);
    let home = tempdir().expect("temp home");
    fetch(home.path(), &source, CancellationToken::new(), no_progress)
        .await
        .expect("fetch");
    let requests = blob_requests(&server, &hex);
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].range_start(), Some(0));
    assert_eq!(requests[1].range_start(), Some(0));
    let target = layer_path(home.path(), &sample, &hex);
    assert_eq!(std::fs::read(&target).expect("layer"), LAYER);
}

#[tokio::test]
async fn too_few_bytes_resume_from_the_part() {
    let hex = sha256_hex(LAYER);
    let sample = Sample::simple(&[LAYER]);
    let (backend, server) = start_backend(sample.clone()).await;
    backend.push_layer(&hex, Action::TooFew(20));
    let source = backend.source(server.port);
    let home = tempdir().expect("temp home");
    fetch(home.path(), &source, CancellationToken::new(), no_progress)
        .await
        .expect("fetch");
    let requests = blob_requests(&server, &hex);
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].range_start(), Some(0));
    assert_eq!(requests[1].range_start(), Some(20));
    let target = layer_path(home.path(), &sample, &hex);
    assert_eq!(std::fs::read(&target).expect("layer"), LAYER);
}

#[tokio::test]
async fn status_416_throws_the_part_away() {
    let hex = sha256_hex(LAYER);
    let sample = Sample::simple(&[LAYER]);
    let (backend, server) = start_backend(sample.clone()).await;
    backend.push_layer(&hex, Action::Status(416));
    let source = backend.source(server.port);
    let home = tempdir().expect("temp home");
    std::fs::create_dir_all(home.path().join("lume-download")).expect("dirs");
    std::fs::write(part_path(home.path(), &hex), &LAYER[..50]).expect("partial part");
    fetch(home.path(), &source, CancellationToken::new(), no_progress)
        .await
        .expect("fetch");
    let requests = blob_requests(&server, &hex);
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].range_start(), Some(50));
    assert_eq!(requests[1].range_start(), Some(0));
    let target = layer_path(home.path(), &sample, &hex);
    assert_eq!(std::fs::read(&target).expect("layer"), LAYER);
}

#[tokio::test]
async fn wrong_bytes_once_is_retried() {
    let hex = sha256_hex(LAYER);
    let sample = Sample::simple(&[LAYER]);
    let (backend, server) = start_backend(sample.clone()).await;
    backend.push_layer(&hex, Action::WrongBody);
    let source = backend.source(server.port);
    let home = tempdir().expect("temp home");
    fetch(home.path(), &source, CancellationToken::new(), no_progress)
        .await
        .expect("fetch");
    let requests = blob_requests(&server, &hex);
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].range_start(), Some(0));
    assert_eq!(requests[1].range_start(), Some(0));
    let target = layer_path(home.path(), &sample, &hex);
    assert_eq!(std::fs::read(&target).expect("layer"), LAYER);
}

#[tokio::test]
async fn wrong_bytes_three_times_is_corrupt() {
    let hex = sha256_hex(LAYER);
    let sample = Sample::simple(&[LAYER]);
    let (backend, server) = start_backend(sample.clone()).await;
    for _ in 0..3 {
        backend.push_layer(&hex, Action::WrongBody);
    }
    let source = backend.source(server.port);
    let home = tempdir().expect("temp home");
    let result = fetch(home.path(), &source, CancellationToken::new(), no_progress).await;
    assert!(matches!(result, Err(FetchError::Corrupt)));
    assert_eq!(blob_requests(&server, &hex).len(), 3);
    assert!(!part_path(home.path(), &hex).exists());
    assert!(!layer_path(home.path(), &sample, &hex).exists());
}

#[tokio::test]
async fn finished_file_with_right_size_is_not_asked_again() {
    let hex = sha256_hex(LAYER);
    let sample = Sample::simple(&[LAYER]);
    let (backend, server) = start_backend(sample.clone()).await;
    let source = backend.source(server.port);
    let home = tempdir().expect("temp home");
    let target = layer_path(home.path(), &sample, &hex);
    std::fs::create_dir_all(target.parent().expect("parent")).expect("dirs");
    let wrong = vec![b'z'; LAYER.len()];
    std::fs::write(&target, &wrong).expect("wrong finished file");
    fetch(home.path(), &source, CancellationToken::new(), no_progress)
        .await
        .expect("fetch");
    assert!(blob_requests(&server, &hex).is_empty());
    assert_eq!(std::fs::read(&target).expect("target"), wrong);
}

#[tokio::test]
async fn process_kill_part_longer_is_discarded() {
    let hex = sha256_hex(LAYER);
    let sample = Sample::simple(&[LAYER]);
    let (backend, server) = start_backend(sample.clone()).await;
    let source = backend.source(server.port);
    let home = tempdir().expect("temp home");
    std::fs::create_dir_all(home.path().join("lume-download")).expect("dirs");
    std::fs::write(part_path(home.path(), &hex), vec![b'q'; LAYER.len() + 10]).expect("long part");
    fetch(home.path(), &source, CancellationToken::new(), no_progress)
        .await
        .expect("fetch");
    let requests = blob_requests(&server, &hex);
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].range_start(), Some(0));
    let target = layer_path(home.path(), &sample, &hex);
    assert_eq!(std::fs::read(&target).expect("layer"), LAYER);
}

#[tokio::test]
async fn process_kill_part_shorter_resumes() {
    let hex = sha256_hex(LAYER);
    let sample = Sample::simple(&[LAYER]);
    let (backend, server) = start_backend(sample.clone()).await;
    let source = backend.source(server.port);
    let home = tempdir().expect("temp home");
    std::fs::create_dir_all(home.path().join("lume-download")).expect("dirs");
    std::fs::write(part_path(home.path(), &hex), &LAYER[..20]).expect("short part");
    fetch(home.path(), &source, CancellationToken::new(), no_progress)
        .await
        .expect("fetch");
    let requests = blob_requests(&server, &hex);
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].range_start(), Some(20));
    let target = layer_path(home.path(), &sample, &hex);
    assert_eq!(std::fs::read(&target).expect("layer"), LAYER);
}

#[tokio::test]
async fn process_kill_part_full_wrong_hash_is_retried() {
    let hex = sha256_hex(LAYER);
    let sample = Sample::simple(&[LAYER]);
    let (backend, server) = start_backend(sample.clone()).await;
    let source = backend.source(server.port);
    let home = tempdir().expect("temp home");
    std::fs::create_dir_all(home.path().join("lume-download")).expect("dirs");
    std::fs::write(part_path(home.path(), &hex), vec![b'q'; LAYER.len()]).expect("bad full part");
    fetch(home.path(), &source, CancellationToken::new(), no_progress)
        .await
        .expect("fetch");
    let requests = blob_requests(&server, &hex);
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].range_start(), Some(0));
    let target = layer_path(home.path(), &sample, &hex);
    assert_eq!(std::fs::read(&target).expect("layer"), LAYER);
}

#[tokio::test]
async fn gone_statuses_fail_at_once() {
    for status in [404_u16, 410_u16] {
        let hex = sha256_hex(LAYER);
        let sample = Sample::simple(&[LAYER]);
        let (backend, server) = start_backend(sample).await;
        backend.push_layer(&hex, Action::Status(status));
        let source = backend.source(server.port);
        let home = tempdir().expect("temp home");
        let started = Instant::now();
        let result = fetch(home.path(), &source, CancellationToken::new(), no_progress).await;
        assert!(matches!(result, Err(FetchError::Gone)));
        assert_eq!(blob_requests(&server, &hex).len(), 1);
        assert!(started.elapsed() < Duration::from_millis(800));
    }
}

#[tokio::test]
async fn server_errors_then_good_succeed() {
    let hex = sha256_hex(LAYER);
    let sample = Sample::simple(&[LAYER]);
    let (backend, server) = start_backend(sample.clone()).await;
    for _ in 0..3 {
        backend.push_layer(&hex, Action::Status(500));
    }
    let source = backend.source(server.port);
    let home = tempdir().expect("temp home");
    fetch(home.path(), &source, CancellationToken::new(), no_progress)
        .await
        .expect("fetch");
    assert_eq!(blob_requests(&server, &hex).len(), 4);
    let target = layer_path(home.path(), &sample, &hex);
    assert_eq!(std::fs::read(&target).expect("layer"), LAYER);
}

#[tokio::test]
async fn stray_parts_are_deleted_when_complete() {
    let sample = Sample::simple(&[&b"one layer"[..]]);
    let (backend, server) = start_backend(sample).await;
    let source = backend.source(server.port);
    let home = tempdir().expect("temp home");
    let dir = home.path().join("lume-download");
    std::fs::create_dir_all(&dir).expect("dirs");
    let stray = dir.join(format!("{}.part", "ab".repeat(32)));
    let keep = dir.join("keep.txt");
    std::fs::write(&stray, b"stray").expect("stray");
    std::fs::write(&keep, b"keep").expect("keep");
    fetch(home.path(), &source, CancellationToken::new(), no_progress)
        .await
        .expect("fetch");
    assert!(!stray.exists());
    assert_eq!(std::fs::read(&keep).expect("keep"), b"keep");
}
