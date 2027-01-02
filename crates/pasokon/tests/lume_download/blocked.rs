use std::path::{Path, PathBuf};

use pasokon::backend::lume::download::{FetchError, fetch};
use tempfile::tempdir;
use tokio_util::sync::CancellationToken;

use crate::support::*;

const LAYER: &[u8] = b"a layer for blocked path tests";

async fn blocked(home: &Path, source: &pasokon::backend::lume::download::Source) -> FetchError {
    match fetch(home, source, CancellationToken::new(), no_progress).await {
        Err(error) => {
            assert!(matches!(error, FetchError::Blocked), "{error:?}");
            error
        }
        Ok(()) => panic!("fetch should be blocked"),
    }
}

fn assert_symlink(path: &Path, target: &Path) {
    let meta = std::fs::symlink_metadata(path).expect("link exists");
    assert!(meta.file_type().is_symlink(), "{path:?} still a symlink");
    assert_eq!(std::fs::read_link(path).expect("read link"), target);
}

fn assert_canary_file(target: &Path) {
    assert_eq!(std::fs::read(target).expect("canary"), b"keep");
}

fn assert_canary_dir(target: &Path) {
    assert_eq!(
        std::fs::read(target.join("marker")).expect("marker"),
        b"keep"
    );
}

#[tokio::test]
async fn links_block_folder_paths_and_stay_untouched() {
    let sample = Sample::simple(&[LAYER]);
    let (backend, server) = start_backend(sample.clone()).await;
    let source = backend.source(server.port);
    let layer_dir = format!("lume-vms/cache/ghcr/trycua/sha256_{}", sample.manifest_hex);
    for relative in [
        "lume-download",
        "lume-vms",
        "lume-vms/cache",
        "lume-vms/cache/ghcr",
        "lume-vms/cache/ghcr/trycua",
        layer_dir.as_str(),
        "bin",
    ] {
        let root = tempdir().expect("root");
        let home = root.path().join("home");
        std::fs::create_dir(&home).expect("home");
        let canary = root.path().join("canary");
        std::fs::create_dir(&canary).expect("canary");
        std::fs::write(canary.join("marker"), b"keep").expect("marker");
        let path = home.join(relative);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("parents");
        std::os::unix::fs::symlink(&canary, &path).expect("symlink");
        blocked(&home, &source).await;
        assert_symlink(&path, &canary);
        assert_canary_dir(&canary);
    }
}

#[tokio::test]
async fn a_symlinked_home_is_blocked_and_untouched() {
    let sample = Sample::single();
    let (backend, server) = start_backend(sample).await;
    let source = backend.source(server.port);
    let root = tempdir().expect("root");
    let canary = root.path().join("canary");
    std::fs::create_dir(&canary).expect("canary");
    let home = root.path().join("home-link");
    std::os::unix::fs::symlink(&canary, &home).expect("symlink");
    blocked(&home, &source).await;
    assert_symlink(&home, &canary);
}

#[tokio::test]
async fn links_and_folders_block_file_paths_and_stay_untouched() {
    let sample = Sample::simple(&[LAYER]);
    let hex = sha256_hex(LAYER);
    let package_hex = sha256_hex(&sample.package);
    let (backend, server) = start_backend(sample.clone()).await;
    let source = backend.source(server.port);
    let layer_rel = format!(
        "lume-vms/cache/ghcr/trycua/sha256_{}/sha256_{hex}",
        sample.manifest_hex
    );
    let paths: Vec<PathBuf> = vec![
        PathBuf::from("lume-download/manifest.json"),
        PathBuf::from(format!("lume-download/{hex}.part")),
        PathBuf::from(format!("lume-download/{package_hex}.part")),
        PathBuf::from(layer_rel),
        PathBuf::from("bin/cua-netgw"),
    ];
    for relative in paths {
        for use_link in [true, false] {
            let root = tempdir().expect("root");
            let home = root.path().join("home");
            std::fs::create_dir(&home).expect("home");
            let path = home.join(&relative);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("parents");
            if use_link {
                let canary = root.path().join("canary");
                std::fs::write(&canary, b"keep").expect("canary");
                std::os::unix::fs::symlink(&canary, &path).expect("symlink");
                blocked(&home, &source).await;
                assert_symlink(&path, &canary);
                assert_canary_file(&canary);
            } else {
                std::fs::create_dir(&path).expect("folder");
                std::fs::write(path.join("marker"), b"keep").expect("marker");
                blocked(&home, &source).await;
                let meta = std::fs::symlink_metadata(&path).expect("folder exists");
                assert!(meta.is_dir());
                assert_eq!(std::fs::read(path.join("marker")).expect("marker"), b"keep");
            }
        }
    }
}
