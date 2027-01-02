//! Ignored live test: fetch the real manifest, the real smallest layer and the real gateway.

use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use pasokon::backend::lume::download::Source;
use pasokon::backend::lume::download::blob;
use pasokon::backend::lume::download::gateway;
use pasokon::backend::lume::download::manifest;
use pasokon::backend::lume::download::pins;
use sha2::{Digest, Sha256};
use tempfile::tempdir;
use tokio_util::sync::CancellationToken;

fn sha256_hex(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

#[tokio::test]
#[ignore = "downloads the real manifest, smallest layer and gateway"]
async fn real_manifest_smallest_layer_and_gateway() {
    let run = async {
        let source = Source::cua();
        let cancel = CancellationToken::new();
        let home = tempdir().expect("temp home");
        let manifest = manifest::get(home.path(), &source, cancel.clone())
            .await
            .expect("real manifest");
        assert_eq!(manifest.layers.len(), pins::IMAGE_LAYER_COUNT);
        let unique = manifest.unique_layers();
        assert_eq!(unique.len(), pins::IMAGE_UNIQUE_COUNT);
        let smallest = unique
            .into_iter()
            .min_by_key(|layer| layer.size)
            .expect("smallest layer");
        let manifest_hex = source
            .manifest_digest
            .strip_prefix("sha256:")
            .expect("manifest hex");
        blob::fetch_layer(
            home.path(),
            &source,
            manifest_hex,
            &smallest,
            cancel.clone(),
        )
        .await
        .expect("smallest layer");
        let layer_dir = home
            .path()
            .join("lume-vms/cache/ghcr/trycua")
            .join(format!("sha256_{manifest_hex}"));
        let layer_path = layer_dir.join(format!("sha256_{}", smallest.digest));
        let layer_bytes = std::fs::read(&layer_path).expect("layer file");
        assert_eq!(layer_bytes.len() as u64, smallest.size);
        assert_eq!(sha256_hex(&layer_bytes), smallest.digest);
        assert_eq!(
            std::fs::metadata(&layer_path)
                .expect("layer meta")
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        assert!(
            !home
                .path()
                .join(format!("lume-download/{}.part", smallest.digest))
                .exists()
        );
        gateway::fetch(home.path(), &source, cancel.clone())
            .await
            .expect("real gateway");
        let gateway_path = home.path().join("bin/cua-netgw");
        let gateway_bytes = std::fs::read(&gateway_path).expect("gateway file");
        assert_eq!(gateway_bytes.len() as u64, pins::GATEWAY_SIZE);
        assert_eq!(sha256_hex(&gateway_bytes), pins::GATEWAY_SHA256);
        assert_eq!(
            std::fs::metadata(&gateway_path)
                .expect("gateway meta")
                .permissions()
                .mode()
                & 0o777,
            0o755
        );
        let package_hex = &source.package_sha256;
        assert!(
            !home
                .path()
                .join(format!("lume-download/{package_hex}.part"))
                .exists()
        );
    };
    tokio::time::timeout(Duration::from_secs(240), run)
        .await
        .expect("live download finished in time");
}
