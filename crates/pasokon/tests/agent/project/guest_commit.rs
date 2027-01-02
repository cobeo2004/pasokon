use std::io::{BufRead as _, BufReader};
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};
use tempfile::TempDir;

use super::guest_support::{
    file_entry, link_entry, ok, run, stage_dir, synced, write_list, write_stage_file,
};
use super::limits_guard::patient_limits;

fn mode(path: &Path) -> u32 {
    std::fs::symlink_metadata(path)
        .expect("meta")
        .permissions()
        .mode()
        & 0o777
}

fn fresh_root() -> (TempDir, std::path::PathBuf) {
    let temp = TempDir::new().expect("temp");
    let root = temp.path().join("workspace");
    std::fs::create_dir_all(root.join(".pasokon")).expect("pasokon");
    (temp, root)
}

#[tokio::test]
async fn commit_places_files_links_modes_times_and_marks_done() {
    let _limits = patient_limits().await;
    let (_temp, root) = fresh_root();
    let stage = "aaaaaaaaaaaaaaaa";
    let files = vec![
        file_entry("doc.txt", b"hello", false),
        file_entry("bin/run", b"run", true),
        file_entry("empty", b"", false),
    ];
    let links = vec![
        link_entry("link.txt", "doc.txt"),
        link_entry("deep/link", "../doc.txt"),
    ];
    write_list(
        &root,
        stage,
        &json!({"source": "s1", "files": files, "links": links}),
    );
    write_stage_file(&root, stage, 0, b"hello");
    write_stage_file(&root, stage, 1, b"run");
    write_stage_file(&root, stage, 2, b"");
    let result = ok(
        &root,
        json!({"op": "commit", "stage": stage, "source": "s1", "need": [0, 1, 2]}),
    );
    assert_eq!(result, json!({"changed": 3, "removed": 0}));
    assert_eq!(std::fs::read(root.join("doc.txt")).expect("doc"), b"hello");
    assert_eq!(std::fs::read(root.join("bin/run")).expect("run"), b"run");
    assert_eq!(std::fs::read(root.join("empty")).expect("empty"), b"");
    assert_eq!(mode(&root.join("doc.txt")), 0o644);
    assert_eq!(mode(&root.join("bin/run")), 0o755);
    assert_eq!(mode(&root.join("empty")), 0o644);
    assert_eq!(
        std::fs::read_link(root.join("link.txt")).expect("link"),
        Path::new("doc.txt")
    );
    assert_eq!(
        std::fs::read_link(root.join("deep/link")).expect("deep link"),
        Path::new("../doc.txt")
    );
    let modified = std::fs::metadata(root.join("doc.txt"))
        .expect("meta")
        .modified()
        .expect("mtime");
    assert!(
        SystemTime::now()
            .duration_since(modified)
            .unwrap_or_default()
            < Duration::from_secs(120)
    );
    let synced: Value =
        serde_json::from_slice(&std::fs::read(root.join(".pasokon/synced.json")).expect("synced"))
            .expect("synced json");
    assert_eq!(
        synced,
        json!({
            "version": 1,
            "source": "s1",
            "state": "done",
            "files": ["bin/run", "deep/link", "doc.txt", "empty", "link.txt"],
        })
    );
    assert!(!stage_dir(&root, stage).exists());

    let stage2 = "bbbbbbbbbbbbbbbb";
    let files2 = vec![file_entry("doc.txt", b"hello", false)];
    let links2 = vec![link_entry("link.txt", "doc.txt")];
    write_list(
        &root,
        stage2,
        &json!({"source": "s1", "files": files2, "links": links2}),
    );
    let result = ok(
        &root,
        json!({"op": "commit", "stage": stage2, "source": "s1", "need": []}),
    );
    assert_eq!(result, json!({"changed": 0, "removed": 3}));
    assert!(!root.join("bin").exists());
    assert!(!root.join("deep").exists());
    assert!(!root.join("empty").exists());
    assert!(root.join("doc.txt").is_file());
    assert!(
        std::fs::symlink_metadata(root.join("link.txt"))
            .expect("link")
            .file_type()
            .is_symlink()
    );

    let stage3 = "cccccccccccccccc";
    let files3 = vec![file_entry("fresh.txt", b"fresh", false)];
    write_list(
        &root,
        stage3,
        &json!({"source": "s2", "files": files3, "links": []}),
    );
    write_stage_file(&root, stage3, 0, b"fresh");
    std::fs::write(root.join("untracked.txt"), b"untracked").expect("untracked");
    let result = ok(
        &root,
        json!({"op": "commit", "stage": stage3, "source": "s2", "need": [0]}),
    );
    assert_eq!(result, json!({"changed": 1, "removed": 2}));
    assert!(!root.join("doc.txt").exists());
    assert!(!root.join("link.txt").exists());
    assert!(!root.join("untracked.txt").exists());
    assert_eq!(
        std::fs::read(root.join("fresh.txt")).expect("fresh"),
        b"fresh"
    );
    assert_eq!(
        serde_json::from_slice::<Value>(
            &std::fs::read(root.join(".pasokon/synced.json")).expect("synced")
        )
        .expect("json"),
        json!({"version": 1, "source": "s2", "state": "done", "files": ["fresh.txt"]})
    );
}

#[tokio::test]
async fn commit_never_follows_a_link_when_making_or_removing_folders() {
    let _limits = patient_limits().await;
    let (temp, root) = fresh_root();
    let outside = temp.path().join("outside");
    std::fs::create_dir_all(&outside).expect("outside");
    std::fs::write(outside.join("keep.txt"), b"keep").expect("keep");
    std::os::unix::fs::symlink(&outside, root.join("sub")).expect("sub link");
    synced(&root, "s1", "done", &[]);
    let stage = "dddddddddddddddd";
    let files = vec![file_entry("sub/x.txt", b"x", false)];
    let links = vec![link_entry("sub/y", "x.txt")];
    write_list(
        &root,
        stage,
        &json!({"source": "s1", "files": files, "links": links}),
    );
    write_stage_file(&root, stage, 0, b"x");
    let result = ok(
        &root,
        json!({"op": "commit", "stage": stage, "source": "s1", "need": [0]}),
    );
    assert_eq!(result, json!({"changed": 1, "removed": 0}));
    assert!(
        !std::fs::symlink_metadata(root.join("sub"))
            .expect("sub")
            .file_type()
            .is_symlink()
    );
    assert!(root.join("sub").is_dir());
    assert_eq!(std::fs::read(root.join("sub/x.txt")).expect("x"), b"x");
    assert_eq!(
        std::fs::read_link(root.join("sub/y")).expect("y"),
        Path::new("x.txt")
    );
    let mut outside_names: Vec<String> = std::fs::read_dir(&outside)
        .expect("outside dir")
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    outside_names.sort();
    assert_eq!(outside_names, vec!["keep.txt"]);
}

#[tokio::test]
async fn commit_clears_files_folders_and_links_in_its_way() {
    let _limits = patient_limits().await;
    let (_temp, root) = fresh_root();
    std::fs::write(root.join("block"), b"block").expect("block file");
    std::fs::create_dir_all(root.join("dirfile")).expect("dirfile");
    std::fs::write(root.join("dirfile/child"), b"child").expect("child");
    std::fs::create_dir_all(root.join("existingdir")).expect("existingdir");
    std::fs::write(root.join("existingdir/child"), b"child").expect("child2");
    synced(&root, "s1", "done", &[]);
    let stage = "eeeeeeeeeeeeeeee";
    let files = vec![
        file_entry("block/inner.txt", b"inner", false),
        file_entry("dirfile", b"now file", false),
    ];
    let links = vec![link_entry("existingdir", "dirfile")];
    write_list(
        &root,
        stage,
        &json!({"source": "s1", "files": files, "links": links}),
    );
    write_stage_file(&root, stage, 0, b"inner");
    write_stage_file(&root, stage, 1, b"now file");
    let result = ok(
        &root,
        json!({"op": "commit", "stage": stage, "source": "s1", "need": [0, 1]}),
    );
    assert_eq!(result, json!({"changed": 2, "removed": 0}));
    assert!(root.join("block").is_dir());
    assert_eq!(
        std::fs::read(root.join("block/inner.txt")).expect("inner"),
        b"inner"
    );
    assert!(root.join("dirfile").is_file());
    assert_eq!(
        std::fs::read(root.join("dirfile")).expect("dirfile"),
        b"now file"
    );
    assert_eq!(
        std::fs::read_link(root.join("existingdir")).expect("existingdir"),
        Path::new("dirfile")
    );
}

#[tokio::test]
async fn commit_waits_for_no_lock_and_answers_busy() {
    let _limits = patient_limits().await;
    let (_temp, root) = fresh_root();
    let stage = "ffffffffffffffff";
    write_list(
        &root,
        stage,
        &json!({"source": "s1", "files": [], "links": []}),
    );
    let lock = root.join(".pasokon/lock");
    let holder_script = "import fcntl, sys, time\nf = open(sys.argv[1], 'a+')\nfcntl.flock(f, fcntl.LOCK_EX)\nprint('locked', flush=True)\ntime.sleep(30)\n";
    let mut holder = Command::new("python3")
        .args(["-I", "-c", holder_script])
        .arg(&lock)
        .stdout(Stdio::piped())
        .spawn()
        .expect("holder");
    let mut line = String::new();
    BufReader::new(holder.stdout.take().expect("stdout"))
        .read_line(&mut line)
        .expect("read");
    assert!(line.contains("locked"), "{line}");
    let answer = run(
        &root,
        json!({"op": "commit", "stage": stage, "source": "s1", "need": []}),
    );
    assert_eq!(answer, json!({"ok": false, "error": "busy"}));
    let _ = holder.kill();
    let _ = holder.wait();
    assert!(!stage_dir(&root, stage).exists(), "the stage must go too");
    write_list(
        &root,
        stage,
        &json!({"source": "s1", "files": [], "links": []}),
    );
    let waited = ok(
        &root,
        json!({"op": "commit", "stage": stage, "source": "s1", "need": []}),
    );
    assert_eq!(waited, json!({"changed": 0, "removed": 0}));
}

#[tokio::test]
async fn cleanup_removes_only_the_stage_and_never_follows_a_link() {
    let _limits = patient_limits().await;
    let (temp, root) = fresh_root();
    let outside = temp.path().join("outside");
    std::fs::create_dir_all(&outside).expect("outside");
    std::fs::write(outside.join("keep.txt"), b"keep").expect("keep");
    let stage = "1111111111111111";
    std::os::unix::fs::symlink(&outside, stage_dir(&root, stage)).expect("stage link");
    let result = ok(&root, json!({"op": "cleanup", "stage": stage}));
    assert_eq!(result, json!({}));
    assert!(
        !root
            .join(".pasokon")
            .join(format!("stage-{stage}"))
            .exists()
    );
    assert_eq!(
        std::fs::read(outside.join("keep.txt")).expect("keep"),
        b"keep"
    );
}
