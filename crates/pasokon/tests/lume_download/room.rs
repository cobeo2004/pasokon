use pasokon::backend::lume::download::fetch;
use pasokon::backend::lume::download::pins::{KEEP_FREE_BYTES, UNPACK_BYTES};
use tempfile::tempdir;
use tokio_util::sync::CancellationToken;

use crate::support::*;

#[tokio::test]
async fn too_little_room_reports_needed_and_free() {
    let layer: &[u8] = b"0123456789";
    let sample = Sample::simple(&[layer]);
    let hex = sha256_hex(layer);
    let (backend, server) = start_backend(sample.clone()).await;
    let mut source = backend.source(server.port);
    source.free_bytes = Some(0);
    let home = tempdir().expect("temp home");
    let result = fetch(home.path(), &source, CancellationToken::new(), no_progress).await;
    let needed = layer.len() as u64 + sample.package.len() as u64 + UNPACK_BYTES + KEEP_FREE_BYTES;
    assert!(matches!(
        result,
        Err(pasokon::backend::lume::download::FetchError::NoRoom { needed: got, free: 0 })
            if got == needed
    ));
    assert!(blob_requests(&server, &hex).is_empty());
    assert!(package_requests(&server).is_empty());
}

#[tokio::test]
async fn exactly_enough_room_succeeds() {
    let layer: &[u8] = b"0123456789";
    let sample = Sample::simple(&[layer]);
    let (backend, server) = start_backend(sample.clone()).await;
    let mut source = backend.source(server.port);
    let needed = layer.len() as u64 + sample.package.len() as u64 + UNPACK_BYTES + KEEP_FREE_BYTES;
    source.free_bytes = Some(needed);
    let home = tempdir().expect("temp home");
    fetch(home.path(), &source, CancellationToken::new(), no_progress)
        .await
        .expect("exact room");
}

#[tokio::test]
async fn partial_parts_reduce_what_is_missing() {
    let layer: &[u8] = b"0123456789";
    let hex = sha256_hex(layer);
    let sample = Sample::simple(&[layer]);
    let (backend, server) = start_backend(sample.clone()).await;
    let mut source = backend.source(server.port);
    source.free_bytes = Some(0);
    let home = tempdir().expect("temp home");
    std::fs::create_dir_all(home.path().join("lume-download")).expect("dirs");
    let part = part_path(home.path(), &hex);
    std::fs::write(&part, &layer[..4]).expect("partial");
    let result = fetch(home.path(), &source, CancellationToken::new(), no_progress).await;
    let needed =
        (layer.len() - 4) as u64 + sample.package.len() as u64 + UNPACK_BYTES + KEEP_FREE_BYTES;
    assert!(matches!(
        result,
        Err(pasokon::backend::lume::download::FetchError::NoRoom { needed: got, free: 0 })
            if got == needed
    ));
    assert_eq!(std::fs::read(&part).expect("part kept"), &layer[..4]);
    assert!(blob_requests(&server, &hex).is_empty());
    assert!(package_requests(&server).is_empty());
}

#[tokio::test]
async fn a_gateway_already_there_removes_the_package_from_missing() {
    let layer: &[u8] = b"0123456789";
    let sample = Sample::simple(&[layer]);
    let (backend, server) = start_backend(sample.clone()).await;
    let home = tempdir().expect("temp home");
    std::fs::create_dir_all(home.path().join("bin")).expect("bin");
    std::fs::write(gateway_path(home.path()), &sample.gateway).expect("gateway");
    let mut source = backend.source(server.port);
    let needed = layer.len() as u64 + UNPACK_BYTES + KEEP_FREE_BYTES;
    source.free_bytes = Some(needed - 1);
    let result = fetch(home.path(), &source, CancellationToken::new(), no_progress).await;
    assert!(matches!(
        result,
        Err(pasokon::backend::lume::download::FetchError::NoRoom { needed: got, free })
            if got == needed && free == needed - 1
    ));
    source.free_bytes = Some(needed);
    fetch(home.path(), &source, CancellationToken::new(), no_progress)
        .await
        .expect("fits");
    assert!(package_requests(&server).is_empty());
}
