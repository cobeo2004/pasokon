use serde_json::json;
use tempfile::TempDir;

use super::guest_support::{
    begin_stage, err, file_entry, ok, stage_dir, synced, write_list, write_stage_file,
};
use super::limits_guard::patient_limits;

fn workspace() -> (TempDir, std::path::PathBuf) {
    let temp = TempDir::new().expect("temp");
    let root = temp.path().join("workspace");
    std::fs::create_dir_all(&root).expect("root");
    (temp, root)
}

fn pasokon(root: &std::path::Path) {
    std::fs::create_dir_all(root.join(".pasokon")).expect("pasokon");
}

#[tokio::test]
async fn holds_reports_the_marker_without_following_links() {
    let _limits = patient_limits().await;
    let (_temp, root) = workspace();
    let holds = |source: &str| {
        ok(&root, json!({"op": "holds", "source": source}))["holds"]
            .as_str()
            .expect("holds")
            .to_string()
    };
    assert_eq!(holds("ours"), "nothing");
    pasokon(&root);
    assert_eq!(holds("ours"), "nothing");
    synced(&root, "ours", "done", &["a.txt"]);
    assert_eq!(holds("ours"), "ours");
    assert_eq!(holds("theirs"), "other");
    synced(&root, "ours", "applying", &["a.txt"]);
    assert_eq!(holds("ours"), "nothing");
    synced(&root, "", "done", &[]);
    assert_eq!(holds("ours"), "nothing");

    let (_temp, root) = workspace();
    let real = root.join("real");
    std::fs::create_dir_all(&real).expect("real");
    std::fs::write(
        real.join("synced.json"),
        serde_json::to_vec(&json!({
            "version": 1, "source": "ours", "state": "done", "files": []
        }))
        .expect("json"),
    )
    .expect("synced");
    std::os::unix::fs::symlink("real", root.join(".pasokon")).expect("link pasokon");
    assert_eq!(
        ok(&root, json!({"op": "holds", "source": "ours"}))["holds"],
        json!("nothing")
    );
}

#[tokio::test]
async fn begin_without_replace_refuses_another_marker_and_touches_nothing() {
    let _limits = patient_limits().await;
    let (_temp, root) = workspace();
    pasokon(&root);
    synced(&root, "other", "done", &["keep.txt"]);
    std::fs::write(root.join("keep.txt"), b"keep").expect("keep");
    let before = super::support::snapshot(&root);
    let error = err(
        &root,
        json!({
            "op": "begin",
            "source": "ours",
            "stage": "aaaaaaaaaaaaaaaa",
            "replace": false
        }),
    );
    assert_eq!(error, "other_project");
    assert_eq!(super::support::snapshot(&root), before);
    assert!(!stage_dir(&root, "aaaaaaaaaaaaaaaa").exists());

    begin_stage(&root, "ours", "bbbbbbbbbbbbbbbb");
    ok(
        &root,
        json!({
            "op": "begin",
            "source": "ours",
            "stage": "cccccccccccccccc",
            "replace": true
        }),
    );
    assert!(stage_dir(&root, "cccccccccccccccc").exists());
}

#[tokio::test]
async fn begin_without_replace_allows_an_empty_folder_or_empty_marker() {
    let _limits = patient_limits().await;
    let (_temp, root) = workspace();
    ok(
        &root,
        json!({
            "op": "begin",
            "source": "ours",
            "stage": "aaaaaaaaaaaaaaaa",
            "replace": false
        }),
    );
    assert!(stage_dir(&root, "aaaaaaaaaaaaaaaa").exists());

    let (_temp, root) = workspace();
    pasokon(&root);
    synced(&root, "", "applying", &[]);
    std::fs::write(root.join("keep.txt"), b"keep").expect("keep");
    ok(
        &root,
        json!({
            "op": "begin",
            "source": "ours",
            "stage": "bbbbbbbbbbbbbbbb",
            "replace": false
        }),
    );
    assert!(root.join("keep.txt").exists());
}

#[tokio::test]
async fn commit_without_replace_refuses_another_marker_after_the_lock() {
    let _limits = patient_limits().await;
    let (_temp, root) = workspace();
    pasokon(&root);
    synced(&root, "other", "done", &["keep.txt"]);
    std::fs::write(root.join("keep.txt"), b"keep").expect("keep");
    let stage = "aaaaaaaaaaaaaaaa";
    write_list(
        &root,
        stage,
        &json!({
            "source": "ours",
            "files": [file_entry("new.txt", b"new", false)],
            "links": []
        }),
    );
    write_stage_file(&root, stage, 0, b"new");
    let error = err(
        &root,
        json!({
            "op": "commit",
            "stage": stage,
            "source": "ours",
            "need": [0],
            "replace": false
        }),
    );
    assert_eq!(error, "other_project");
    assert_eq!(std::fs::read(root.join("keep.txt")).expect("keep"), b"keep");
    assert!(!root.join("new.txt").exists());
    let marker: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root.join(".pasokon/synced.json")).expect("synced"))
            .expect("json");
    assert_eq!(marker["source"], json!("other"));
    assert_eq!(marker["state"], json!("done"));
}

#[tokio::test]
async fn commit_without_replace_allows_an_empty_workspace() {
    let _limits = patient_limits().await;
    let (_temp, root) = workspace();
    pasokon(&root);
    let stage = "aaaaaaaaaaaaaaaa";
    write_list(
        &root,
        stage,
        &json!({
            "source": "ours",
            "files": [file_entry("new.txt", b"new", false)],
            "links": []
        }),
    );
    write_stage_file(&root, stage, 0, b"new");
    ok(
        &root,
        json!({
            "op": "commit",
            "stage": stage,
            "source": "ours",
            "need": [0],
            "replace": false
        }),
    );
    assert_eq!(std::fs::read(root.join("new.txt")).expect("new"), b"new");
}
