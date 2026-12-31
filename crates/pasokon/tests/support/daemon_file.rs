#![allow(dead_code)]
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use serde_json::json;

pub fn data_dir(home: &Path) -> PathBuf {
    home.join("Library")
        .join("Application Support")
        .join("pasokon")
}

pub fn write_mode(path: &Path, bytes: &[u8], mode: u32) -> PathBuf {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent");
        let permissions = fs::Permissions::from_mode(0o700);
        fs::set_permissions(parent, permissions).expect("parent mode");
    }
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true).mode(mode);
    let mut file = options.open(path).expect("open write");
    let permissions = fs::Permissions::from_mode(mode);
    file.set_permissions(permissions).expect("file mode");
    file.write_all(bytes).expect("write file");
    file.flush().expect("flush file");
    path.to_path_buf()
}

pub fn write_info(dir: &Path, port: u16, pid: u32, token: &str) -> PathBuf {
    let text = json!({
        "port": port,
        "pid": pid,
        "version": "0.1.0",
        "protocol": 1,
        "token": token,
    })
    .to_string();
    write_mode(&dir.join("daemon.json"), text.as_bytes(), 0o600)
}

pub fn write_harness_info(harness: &crate::harness::Harness, dir: &Path) -> PathBuf {
    write_info(
        dir,
        harness.port(),
        std::process::id(),
        harness.server.agent_token(),
    )
}
