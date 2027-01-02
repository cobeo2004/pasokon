use std::collections::BTreeSet;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use pasokon::backend::lume::download::fetch;
use tempfile::tempdir;
use tokio_util::sync::CancellationToken;

use crate::support::*;

fn mode(path: &Path) -> u32 {
    std::fs::symlink_metadata(path)
        .expect("metadata")
        .permissions()
        .mode()
        & 0o777
}

fn names(dir: &Path) -> BTreeSet<String> {
    std::fs::read_dir(dir)
        .expect("read dir")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

#[tokio::test]
async fn folder_and_file_modes_are_private() {
    let layer: &[u8] = b"the layer";
    let hex = sha256_hex(layer);
    let sample = Sample::simple(&[layer]);
    let (backend, server) = start_backend(sample.clone()).await;
    let source = backend.source(server.port);
    let home = tempdir().expect("temp home");
    fetch(home.path(), &source, CancellationToken::new(), no_progress)
        .await
        .expect("fetch");
    let layer_dir = home
        .path()
        .join("lume-vms/cache/ghcr/trycua")
        .join(format!("sha256_{}", sample.manifest_hex));
    for dir in [
        home.path().to_path_buf(),
        home.path().join("lume-download"),
        home.path().join("lume-vms"),
        home.path().join("lume-vms/cache"),
        home.path().join("lume-vms/cache/ghcr"),
        home.path().join("lume-vms/cache/ghcr/trycua"),
        layer_dir.clone(),
        home.path().join("bin"),
    ] {
        assert_eq!(mode(&dir), 0o700, "folder {dir:?}");
    }
    let target = layer_path(home.path(), &sample, &hex);
    assert_eq!(mode(&target), 0o600);
    assert_eq!(mode(&manifest_path(home.path())), 0o600);
    assert_eq!(mode(&gateway_path(home.path())), 0o755);
    assert_eq!(
        names(&home.path().join("lume-download")),
        BTreeSet::from(["lock".to_string(), "manifest.json".to_string()])
    );
    assert_eq!(
        names(&home.path().join("bin")),
        BTreeSet::from(["cua-netgw".to_string()])
    );
    assert_eq!(names(&layer_dir), BTreeSet::from([format!("sha256_{hex}")]));
}
