use std::path::Path;

use serde_json::{Value, json};
use tempfile::TempDir;

use super::guest_support::{
    begin_stage, file_entry, link_entry, run, synced, write_list, write_stage_file,
};
use super::limits_guard::patient_limits;

const STAGE: &str = "abababababababab";

fn fresh_root() -> (TempDir, std::path::PathBuf) {
    let temp = TempDir::new().expect("temp");
    let root = temp.path().join("workspace");
    std::fs::create_dir_all(&root).expect("root");
    (temp, root)
}

fn write(path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("parents");
    std::fs::write(path, bytes).expect("write");
}

fn commit(
    root: &Path,
    source: &str,
    files: Vec<Value>,
    links: Vec<Value>,
    need: &[usize],
) -> Value {
    std::fs::create_dir_all(root.join(".pasokon")).expect("pasokon");
    write_list(
        root,
        STAGE,
        &json!({"source": source, "files": files, "links": links}),
    );
    for index in need {
        write_stage_file(root, STAGE, *index, b"new");
    }
    run(
        root,
        json!({"op": "commit", "stage": STAGE, "source": source, "need": need}),
    )
}

#[tokio::test]
async fn a_renamed_folder_with_a_link_left_in_its_place_keeps_its_files() {
    let _limits = patient_limits().await;
    let (_temp, root) = fresh_root();
    write(&root.join("a/f.txt"), b"new");
    synced(&root, "s1", "done", &["a/f.txt"]);
    let answer = commit(
        &root,
        "s1",
        vec![file_entry("b/f.txt", b"new", false)],
        vec![link_entry("a", "b")],
        &[0],
    );
    assert_eq!(answer["ok"], json!(true), "{answer}");
    assert_eq!(
        std::fs::read(root.join("b/f.txt")).expect("b/f.txt"),
        b"new"
    );
}

#[tokio::test]
async fn old_paths_are_never_removed_through_a_link() {
    let _limits = patient_limits().await;
    let (temp, root) = fresh_root();
    let outside = temp.path().join("outside");
    write(&outside.join("x/keep.txt"), b"keep");
    std::os::unix::fs::symlink(&outside, root.join("d")).expect("link");
    synced(&root, "s1", "done", &["d/x/keep.txt"]);
    let answer = commit(&root, "s1", vec![], vec![], &[]);
    assert_eq!(
        answer,
        json!({"ok": true, "result": {"changed": 0, "removed": 0}})
    );
    assert_eq!(
        std::fs::read(outside.join("x/keep.txt")).expect("kept"),
        b"keep"
    );
}

#[tokio::test]
async fn files_made_after_begin_are_not_wiped_by_a_first_commit() {
    let _limits = patient_limits().await;
    let (_temp, root) = fresh_root();
    begin_stage(&root, "s1", STAGE);
    write(&root.join("tool/made.txt"), b"made");
    let answer = commit(
        &root,
        "s1",
        vec![file_entry("f.txt", b"new", false)],
        vec![],
        &[0],
    );
    assert_eq!(answer, json!({"ok": false, "error": "not_ours"}));
    assert_eq!(
        std::fs::read(root.join("tool/made.txt")).expect("kept"),
        b"made"
    );
    assert!(!root.join(".pasokon/synced.json").exists());
}

#[tokio::test]
async fn a_comparison_from_before_another_source_took_over_changes_nothing() {
    let _limits = patient_limits().await;
    let (_temp, root) = fresh_root();
    write(&root.join("theirs.txt"), b"theirs");
    synced(&root, "s2", "done", &["theirs.txt"]);
    let answer = commit(
        &root,
        "s1",
        vec![file_entry("f.txt", b"new", false)],
        vec![],
        &[],
    );
    assert_eq!(answer, json!({"ok": false, "error": "busy"}));
    assert_eq!(
        std::fs::read(root.join("theirs.txt")).expect("kept"),
        b"theirs"
    );
}
