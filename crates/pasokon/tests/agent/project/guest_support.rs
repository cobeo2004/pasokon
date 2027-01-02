#![allow(dead_code)]
//! Helpers for running the real guest program directly on a temporary folder.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use flate2::Compression;
use flate2::write::ZlibEncoder;
use serde_json::{Value, json};

use super::support::sha256_hex;

#[path = "../../../src/daemon/desktop/project/guest/program.rs"]
mod program;
use program::PROGRAM;

pub fn run(root: &Path, request: Value) -> Value {
    let mut child = Command::new("python3")
        .arg("-I")
        .arg("-c")
        .arg(PROGRAM)
        .arg(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn python3");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(request.to_string().as_bytes())
        .expect("write request");
    let output = child.wait_with_output().expect("wait guest");
    assert!(
        output.status.success(),
        "guest failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap_or_else(|_| {
        panic!(
            "guest answer is not JSON: stdout={} stderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

pub fn ok(root: &Path, request: Value) -> Value {
    let answer = run(root, request);
    assert_eq!(answer["ok"], json!(true), "{answer}");
    answer["result"].clone()
}

pub fn err(root: &Path, request: Value) -> String {
    let answer = run(root, request);
    assert_eq!(answer["ok"], json!(false), "{answer}");
    answer["error"].as_str().expect("error string").to_string()
}

pub fn file_entry(path: &str, bytes: &[u8], exec: bool) -> Value {
    json!({
        "path": path,
        "size": bytes.len(),
        "sha256": sha256_hex(bytes),
        "exec": exec,
    })
}

pub fn link_entry(path: &str, target: &str) -> Value {
    json!({"path": path, "target": target})
}

pub fn stage_dir(root: &Path, stage: &str) -> PathBuf {
    root.join(".pasokon").join(format!("stage-{stage}"))
}

pub fn write_list(root: &Path, stage: &str, list: &Value) {
    let dir = stage_dir(root, stage);
    std::fs::create_dir_all(dir.join("parts")).expect("stage parts");
    std::fs::write(
        dir.join("list.json"),
        serde_json::to_vec(list).expect("list json"),
    )
    .expect("write list");
}

pub fn write_stage_file(root: &Path, stage: &str, index: usize, bytes: &[u8]) {
    let dir = stage_dir(root, stage);
    std::fs::create_dir_all(dir.join("files")).expect("stage files");
    std::fs::write(dir.join("files").join(index.to_string()), bytes).expect("stage file");
}

pub fn compress(contents: &[&[u8]]) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::new(1));
    for content in contents {
        encoder.write_all(content).expect("compress");
    }
    encoder.finish().expect("finish zlib")
}

pub fn write_parts(root: &Path, stage: &str, data: &[u8], chunk: usize) {
    let parts = stage_dir(root, stage).join("parts");
    std::fs::create_dir_all(&parts).expect("parts dir");
    for (index, piece) in data.chunks(chunk).enumerate() {
        std::fs::write(parts.join(format!("{index:04}")), piece).expect("part");
    }
}

pub fn begin_stage(root: &Path, source: &str, stage: &str) {
    ok(
        root,
        json!({"op": "begin", "source": source, "stage": stage}),
    );
}

pub fn synced(root: &Path, source: &str, state: &str, files: &[&str]) {
    let dir = root.join(".pasokon");
    std::fs::create_dir_all(&dir).expect("pasokon dir");
    std::fs::write(
        dir.join("synced.json"),
        serde_json::to_vec(&json!({
            "version": 1,
            "source": source,
            "state": state,
            "files": files,
        }))
        .expect("synced json"),
    )
    .expect("write synced");
}
