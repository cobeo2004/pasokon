//! Two downloads at once, and what stays behind after a stop.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

use pasokon::backend::lume::download::{FetchError, fetch};
use tempfile::tempdir;
use tokio_util::sync::CancellationToken;

use crate::support::*;

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .expect("folder")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

#[tokio::test]
async fn a_second_download_is_busy_until_the_first_ends() {
    let sample = Sample::simple(&[b"one layer"]);
    let (backend, server) = start_backend(sample).await;
    backend.push_manifest(Action::Hold);
    let source = backend.source(server.port);
    let home = tempdir().expect("home");
    let cancel = CancellationToken::new();
    let (path, first_source, token) = (home.path().to_path_buf(), source.clone(), cancel.clone());
    let first = tokio::spawn(async move { fetch(&path, &first_source, token, |_| {}).await });
    wait_until(|| !manifest_requests(&server).is_empty()).await;
    let second = fetch(home.path(), &source, CancellationToken::new(), no_progress).await;
    assert_eq!(second, Err(FetchError::Busy));
    cancel.cancel();
    assert_eq!(first.await.expect("join"), Err(FetchError::Cancelled));
    backend.with_state(|state| state.manifest_script.clear());
    fetch(home.path(), &source, CancellationToken::new(), no_progress)
        .await
        .expect("the lock ended with the first");
}

#[tokio::test]
async fn always_too_many_bytes_is_corrupt_after_three_tries() {
    let data = b"a layer of one size";
    let hex = sha256_hex(data);
    let (backend, server) = start_backend(Sample::simple(&[data])).await;
    for _ in 0..9 {
        backend.push_layer(&hex, Action::TooMany(5));
    }
    let source = backend.source(server.port);
    let home = tempdir().expect("home");
    let result = fetch(home.path(), &source, CancellationToken::new(), no_progress).await;
    assert_eq!(result, Err(FetchError::Corrupt));
    assert_eq!(blob_requests(&server, &hex).len(), 3);
}

#[tokio::test]
async fn one_bad_answer_of_the_token_service_is_tried_again() {
    for status in [401, 403, 500] {
        let data = b"a layer cut once";
        let hex = sha256_hex(data);
        let (backend, server) = start_backend(Sample::simple(&[data])).await;
        backend.with_state(|state| state.token_expires_in = Some(30));
        backend.push_layer(&hex, Action::CutAfter(4));
        let source = backend.source(server.port);
        let home = tempdir().expect("home");
        let path = home.path().to_path_buf();
        let task = tokio::spawn(async move {
            fetch(&path, &source, CancellationToken::new(), no_progress).await
        });
        wait_until(|| !manifest_requests(&server).is_empty()).await;
        backend.with_state(|state| state.token_status = Some(status));
        tokio::time::sleep(Duration::from_millis(60)).await;
        backend.with_state(|state| state.token_status = None);
        assert_eq!(task.await.expect("join"), Ok(()), "{status}");
    }
}

#[tokio::test]
async fn a_complete_download_needs_no_room_and_leaves_only_its_files() {
    let sample = Sample::simple(&[b"one layer"]);
    let (backend, server) = start_backend(sample.clone()).await;
    let mut source = backend.source(server.port);
    let home = tempdir().expect("home");
    fetch(home.path(), &source, CancellationToken::new(), no_progress)
        .await
        .expect("first");
    // As a process leaves it that was stopped between the gateway and the end.
    let gateway = gateway_path(home.path());
    std::fs::set_permissions(&gateway, std::fs::Permissions::from_mode(0o600)).expect("mode");
    std::fs::write(
        part_path(home.path(), &sha256_hex(&sample.package)),
        &sample.package,
    )
    .expect("package");
    let download = home.path().join("lume-download");
    std::fs::write(download.join(".manifest.tmp-1-0"), b"half").expect("temp");
    std::fs::write(home.path().join("bin/.cua-netgw.tmp-1-0"), b"half").expect("temp");
    std::fs::write(home.path().join("bin/other"), b"not ours").expect("other");
    source.free_bytes = Some(0);
    fetch(home.path(), &source, CancellationToken::new(), no_progress)
        .await
        .expect("nothing is missing");
    assert_eq!(names(&download), ["lock", "manifest.json"]);
    assert_eq!(names(&home.path().join("bin")), ["cua-netgw", "other"]);
    let mode = std::fs::metadata(&gateway).expect("gateway").permissions();
    assert_eq!(mode.mode() & 0o777, 0o755);
}

#[tokio::test]
async fn a_part_with_a_second_name_is_blocked_and_untouched() {
    let data = b"a layer with a part";
    let hex = sha256_hex(data);
    let (backend, server) = start_backend(Sample::simple(&[data])).await;
    let source = backend.source(server.port);
    let home = tempdir().expect("home");
    let download = home.path().join("lume-download");
    std::fs::create_dir(&download).expect("folder");
    for content in [&b""[..], &data[..5]] {
        let other = home.path().join("other");
        std::fs::write(&other, content).expect("other");
        let _ = std::fs::remove_file(part_path(home.path(), &hex));
        std::fs::hard_link(&other, part_path(home.path(), &hex)).expect("link");
        let result = fetch(home.path(), &source, CancellationToken::new(), no_progress).await;
        assert_eq!(result, Err(FetchError::Blocked));
        assert_eq!(std::fs::read(&other).expect("other"), content);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_download_dropped_while_the_gateway_is_written_leaves_no_temporary_file() {
    let gateway = vec![7u8; 8 * 1024 * 1024];
    let package = zip_store(&[("cua/bin/cua-netgw", &gateway)]);
    let (backend, server) = start_backend(Sample::single().with_package(package, gateway)).await;
    let mut source = backend.source(server.port);
    source.limits.stall = Duration::from_secs(60);
    let home = tempdir().expect("home");
    let (path, bin) = (home.path().to_path_buf(), home.path().join("bin"));
    let task =
        tokio::spawn(
            async move { fetch(&path, &source, CancellationToken::new(), no_progress).await },
        );
    let mut seen = false;
    for _ in 0..30_000 {
        seen = std::fs::read_dir(&bin).is_ok_and(|mut dir| dir.next().is_some());
        if seen {
            break;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    assert!(seen, "the gateway was being written");
    task.abort();
    let _ = task.await;
    // The file's own task ends just after the download that was dropped.
    for _ in 0..5_000 {
        if names(&bin).iter().all(|name| name == "cua-netgw") {
            return;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    panic!("a temporary file stayed");
}
