use std::collections::BTreeMap;
use std::time::Duration;

use pasokon::backend::lume::download::{FetchError, fetch};
use tempfile::tempdir;
use tokio_util::sync::CancellationToken;

use crate::support::*;

#[tokio::test]
async fn initial_progress_counts_disk_and_final_reaches_total() {
    let first: &[u8] = b"first layer bytes";
    let second: &[u8] = b"second layer is longer here";
    let sample = Sample::simple(&[first, second]);
    let first_hex = sha256_hex(first);
    let second_hex = sha256_hex(second);
    let total = first.len() as u64 + second.len() as u64 + sample.package.len() as u64;
    let (backend, server) = start_backend(sample.clone()).await;
    let source = backend.source(server.port);
    let home = tempdir().expect("temp home");
    let first_target = layer_path(home.path(), &sample, &first_hex);
    std::fs::create_dir_all(first_target.parent().expect("parent")).expect("layer dirs");
    std::fs::write(&first_target, first).expect("finished layer");
    std::fs::create_dir_all(home.path().join("lume-download")).expect("download dir");
    std::fs::write(part_path(home.path(), &second_hex), &second[..10]).expect("partial part");
    let log = ProgressLog::new();
    fetch(
        home.path(),
        &source,
        CancellationToken::new(),
        log.callback(),
    )
    .await
    .expect("fetch");
    let events = log.events();
    assert!(events.len() >= 2);
    let initial = events[0].1;
    assert_eq!(initial.done, (first.len() + 10) as u64);
    assert_eq!(initial.total, total);
    assert_eq!(events.last().expect("last").1.done, total);
    assert!(events.iter().all(|(_, progress)| progress.done <= total));
    assert!(blob_requests(&server, &first_hex).is_empty());
    assert_eq!(
        blob_requests(&server, &second_hex)[0].range_start(),
        Some(10)
    );
}

#[tokio::test]
async fn progress_is_at_most_twice_a_second_with_one_final() {
    let data = vec![b'a'; 512 * 1024];
    let hex = sha256_hex(&data);
    let sample = Sample::simple(&[data.as_slice()]);
    let total = data.len() as u64 + sample.package.len() as u64;
    let (backend, server) = start_backend(sample).await;
    backend.push_layer(
        &hex,
        Action::Trickle {
            chunk: 32 * 1024,
            delay: Duration::from_millis(60),
        },
    );
    let source = backend.source(server.port);
    let home = tempdir().expect("temp home");
    let log = ProgressLog::new();
    fetch(
        home.path(),
        &source,
        CancellationToken::new(),
        log.callback(),
    )
    .await
    .expect("fetch");
    let events = log.events();
    assert!(events.len() >= 2);
    assert_eq!(events.last().expect("last").1.done, total);
    for pair in events[..events.len().saturating_sub(1)].windows(2) {
        let gap = pair[1].0.duration_since(pair[0].0);
        assert!(gap >= Duration::from_millis(430), "gap {gap:?}");
    }
    assert!(
        events
            .iter()
            .all(|(_, progress)| progress.done <= total && progress.total == total)
    );
}

#[tokio::test]
async fn progress_drops_only_when_a_part_is_thrown_away() {
    let expected = vec![b'a'; 512 * 1024];
    let wrong = vec![b'b'; expected.len()];
    let hex = sha256_hex(&expected);
    let blobs = BTreeMap::from([(hex.clone(), wrong)]);
    let sample = Sample::from_entries(vec![(hex.clone(), expected.len() as u64)], blobs);
    let total = expected.len() as u64 + sample.package.len() as u64;
    let (backend, server) = start_backend(sample).await;
    backend.push_layer(
        &hex,
        Action::Trickle {
            chunk: 32 * 1024,
            delay: Duration::from_millis(60),
        },
    );
    let source = backend.source(server.port);
    let home = tempdir().expect("temp home");
    let log = ProgressLog::new();
    let result = fetch(
        home.path(),
        &source,
        CancellationToken::new(),
        log.callback(),
    )
    .await;
    assert!(matches!(result, Err(FetchError::Corrupt)));
    let events = log.events();
    assert!(events.len() >= 3);
    assert!(
        events
            .iter()
            .all(|(_, progress)| progress.done <= total && progress.total == total)
    );
    assert!(
        events
            .windows(2)
            .any(|pair| pair[1].1.done < pair[0].1.done)
    );
}

#[tokio::test]
async fn duplicate_layers_count_once_in_total() {
    let data: &[u8] = b"the same layer three times";
    let hex = sha256_hex(data);
    let blobs = BTreeMap::from([(hex.clone(), data.to_vec())]);
    let entries = vec![(hex.clone(), data.len() as u64); 3];
    let sample = Sample::from_entries(entries, blobs);
    let total = data.len() as u64 + sample.package.len() as u64;
    let (backend, server) = start_backend(sample).await;
    let source = backend.source(server.port);
    let home = tempdir().expect("temp home");
    let log = ProgressLog::new();
    fetch(
        home.path(),
        &source,
        CancellationToken::new(),
        log.callback(),
    )
    .await
    .expect("fetch");
    let events = log.events();
    assert_eq!(events[0].1.total, total);
    assert_eq!(events[0].1.done, 0);
    assert_eq!(events.last().expect("last").1.done, total);
}
