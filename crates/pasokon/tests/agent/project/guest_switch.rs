use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;

use serde_json::{Value, json};
use tempfile::TempDir;

use super::guest_support::{begin_stage, err, file_entry, ok, write_list, write_stage_file};
use super::limits_guard::patient_limits;
use super::support::snapshot;

const A_STAGE: &str = "aaaaaaaaaaaaaaaa";
const B_STAGE: &str = "bbbbbbbbbbbbbbbb";
const RETRY_STAGE: &str = "cccccccccccccccc";
const SOURCE_A: &str = "source-a";
const SOURCE_B: &str = "source-b";
const ALPHA: &[u8] = b"alpha";
const A2: &[u8] = b"a2";
const BETA: &[u8] = b"beta";
const SECOND: &[u8] = b"second";
const A_FILES: &[(&str, &[u8])] = &[("alpha.txt", ALPHA), ("a2.txt", A2)];
const B_FILES: &[(&str, &[u8])] = &[("beta.txt", BETA), ("second.txt", SECOND)];

fn prepare(root: &Path, stage: &str, source: &str, files: &[(&str, &[u8])]) {
    begin_stage(root, source, stage);
    let entries: Vec<Value> = files
        .iter()
        .map(|(path, bytes)| file_entry(path, bytes, false))
        .collect();
    write_list(
        root,
        stage,
        &json!({"source": source, "files": entries, "links": []}),
    );
    for (index, (_, bytes)) in files.iter().enumerate() {
        write_stage_file(root, stage, index, bytes);
    }
}

fn synced(root: &Path) -> Value {
    let bytes = std::fs::read(root.join(".pasokon/synced.json")).expect("synced");
    serde_json::from_slice(&bytes).expect("synced json")
}

fn root_paths(root: &Path) -> Vec<String> {
    snapshot(root)
        .keys()
        .filter(|path| *path != ".pasokon" && !path.starts_with(".pasokon/"))
        .cloned()
        .collect()
}

fn write_file(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("parent");
    }
    std::fs::write(path, bytes).expect("write file");
}

fn add_computer_files(root: &Path) {
    write_file(&root.join("node_modules/x/keep.js"), b"keep");
}

fn lock_a_directory(root: &Path) {
    let locked = root.join("locked");
    std::fs::create_dir_all(&locked).expect("locked dir");
    std::fs::write(locked.join("keep.txt"), b"locked").expect("locked file");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o500)).expect("locked mode");
}

#[tokio::test]
async fn an_interrupted_switch_keeps_the_old_source_and_wipes_on_retry() {
    let _limits = patient_limits().await;
    let temp = TempDir::new().expect("temp");
    let root = temp.path().join("workspace");
    prepare(&root, A_STAGE, SOURCE_A, A_FILES);
    let first = ok(
        &root,
        json!({"op": "commit", "stage": A_STAGE, "source": SOURCE_A, "need": [0, 1]}),
    );
    assert_eq!(first, json!({"changed": 2, "removed": 0}));
    add_computer_files(&root);
    lock_a_directory(&root);

    prepare(&root, B_STAGE, SOURCE_B, B_FILES);
    let failure = err(
        &root,
        json!({"op": "commit", "stage": B_STAGE, "source": SOURCE_B, "need": [0, 1]}),
    );
    assert_eq!(failure, "backend");
    let state = synced(&root);
    assert_eq!(state["source"], json!(SOURCE_A), "{state}");
    assert_eq!(state["state"], json!("applying"), "{state}");
    let locked = root.join("locked");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755))
        .expect("restore mode");

    prepare(&root, RETRY_STAGE, SOURCE_B, B_FILES);
    let compare = ok(&root, json!({"op": "compare", "stage": RETRY_STAGE}));
    assert_eq!(compare, json!({"need": [0, 1]}));
    let committed = ok(
        &root,
        json!({"op": "commit", "stage": RETRY_STAGE, "source": SOURCE_B, "need": [0, 1]}),
    );
    assert_eq!(committed["changed"], json!(2), "{committed}");
    assert_eq!(root_paths(&root), vec!["beta.txt", "second.txt"]);
    assert!(!root.join("node_modules").exists());
    assert!(!root.join("locked").exists());
    let state = synced(&root);
    assert_eq!(
        state,
        json!({
            "version": 1,
            "source": SOURCE_B,
            "state": "done",
            "files": ["beta.txt", "second.txt"],
        })
    );
}

#[tokio::test]
async fn a_switch_to_another_source_leaves_only_the_new_project() {
    let _limits = patient_limits().await;
    let temp = TempDir::new().expect("temp");
    let root = temp.path().join("workspace");
    prepare(&root, A_STAGE, SOURCE_A, A_FILES);
    let first = ok(
        &root,
        json!({"op": "commit", "stage": A_STAGE, "source": SOURCE_A, "need": [0, 1]}),
    );
    assert_eq!(first, json!({"changed": 2, "removed": 0}));
    add_computer_files(&root);

    prepare(&root, B_STAGE, SOURCE_B, B_FILES);
    let committed = ok(
        &root,
        json!({"op": "commit", "stage": B_STAGE, "source": SOURCE_B, "need": [0, 1]}),
    );
    assert_eq!(committed, json!({"changed": 2, "removed": 2}));
    assert_eq!(root_paths(&root), vec!["beta.txt", "second.txt"]);
    assert!(!root.join("node_modules").exists());
    assert_eq!(
        synced(&root),
        json!({
            "version": 1,
            "source": SOURCE_B,
            "state": "done",
            "files": ["beta.txt", "second.txt"],
        })
    );
}
