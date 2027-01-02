use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::process::Command;

use serde_json::json;
use tempfile::TempDir;

use super::guest_support::{
    begin_stage, compress, err, file_entry, ok, stage_dir, write_list, write_parts,
};
use super::limits_guard::patient_limits;
use super::support::sha256_hex;

const STAGE: &str = "0123456789abcdef";

fn mode(path: &Path) -> u32 {
    std::fs::symlink_metadata(path)
        .expect("meta")
        .permissions()
        .mode()
        & 0o777
}

#[tokio::test]
async fn begin_makes_workspace_and_stage_and_cleans_old_stages() {
    let _limits = patient_limits().await;
    let temp = TempDir::new().expect("temp");
    let root = temp.path().join("workspace");
    let result = ok(
        &root,
        json!({"op": "begin", "source": "abc", "stage": STAGE}),
    );
    assert_eq!(result, json!({}));
    assert!(root.is_dir());
    assert_eq!(mode(&root), 0o755);
    let stage = stage_dir(&root, STAGE);
    assert_eq!(mode(&stage), 0o700);
    assert_eq!(mode(&stage.join("parts")), 0o700);
    assert_eq!(
        std::fs::read_dir(stage.join("parts"))
            .expect("parts")
            .count(),
        0
    );

    let old = root.join(".pasokon/stage-aaaaaaaaaaaaaaaa");
    let recent = root.join(".pasokon/stage-bbbbbbbbbbbbbbbb");
    std::fs::create_dir_all(old.join("parts")).expect("old stage");
    std::fs::write(old.join("parts/0000"), b"old").expect("old part");
    std::fs::create_dir_all(&recent).expect("recent stage");
    let touched = Command::new("touch")
        .args(["-t", "202001010000"])
        .arg(&old)
        .status()
        .expect("touch");
    assert!(touched.success());
    begin_stage(&root, "abc", "cccccccccccccccc");
    assert!(!old.exists(), "old stage not removed");
    assert!(recent.is_dir(), "recent stage removed");
    assert!(stage_dir(&root, "cccccccccccccccc").is_dir());
}

#[tokio::test]
async fn begin_refuses_a_link_file_or_foreign_workspace() {
    let _limits = patient_limits().await;
    let temp = TempDir::new().expect("temp");
    let target = temp.path().join("target");
    std::fs::create_dir_all(&target).expect("target");
    std::fs::write(target.join("keep.txt"), b"keep").expect("keep");
    let root = temp.path().join("workspace");
    std::os::unix::fs::symlink(&target, &root).expect("root link");
    assert_eq!(
        err(
            &root,
            json!({"op": "begin", "source": "abc", "stage": STAGE})
        ),
        "no_folder"
    );
    assert!(target.join("keep.txt").exists());
    assert!(!target.join(".pasokon").exists());

    let file_root = temp.path().join("file-root");
    std::fs::write(&file_root, b"file").expect("root file");
    assert_eq!(
        err(
            &file_root,
            json!({"op": "begin", "source": "abc", "stage": STAGE})
        ),
        "no_folder"
    );
    assert_eq!(std::fs::read(&file_root).expect("file"), b"file");

    let foreign = temp.path().join("foreign");
    std::fs::create_dir_all(&foreign).expect("foreign");
    std::fs::write(foreign.join("mine.txt"), b"mine").expect("foreign file");
    assert_eq!(
        err(
            &foreign,
            json!({"op": "begin", "source": "abc", "stage": STAGE})
        ),
        "not_ours"
    );
    assert!(!foreign.join(".pasokon").exists());
    assert_eq!(
        std::fs::read(foreign.join("mine.txt")).expect("mine"),
        b"mine"
    );

    let empty = temp.path().join("empty");
    std::fs::create_dir_all(&empty).expect("empty");
    ok(
        &empty,
        json!({"op": "begin", "source": "abc", "stage": STAGE}),
    );

    let ours = temp.path().join("ours");
    std::fs::create_dir_all(ours.join(".pasokon")).expect("ours");
    std::fs::write(ours.join("keep.txt"), b"keep").expect("ours file");
    super::guest_support::synced(&ours, "old", "done", &["keep.txt"]);
    ok(
        &ours,
        json!({"op": "begin", "source": "new", "stage": STAGE}),
    );
}

fn compare_fixture() -> (TempDir, std::path::PathBuf) {
    let temp = TempDir::new().expect("temp");
    let root = temp.path().join("workspace");
    std::fs::create_dir_all(root.join("realdir")).expect("realdir");
    std::fs::write(root.join("good.txt"), b"good").expect("good");
    std::fs::write(root.join("sizewrong.txt"), b"12345").expect("size");
    std::fs::write(root.join("hashwrong.txt"), b"right").expect("hash");
    std::fs::write(root.join("execwrong.txt"), b"exec").expect("exec");
    std::fs::write(root.join("realdir/x.txt"), b"x").expect("x");
    std::os::unix::fs::symlink("realdir", root.join("linkdir")).expect("linkdir");
    std::os::unix::fs::symlink("good.txt", root.join("sym.txt")).expect("sym");
    let files = vec![
        file_entry("good.txt", b"good", false),
        file_entry("missing.txt", b"m", false),
        file_entry("sizewrong.txt", b"12", false),
        json!({"path": "hashwrong.txt", "size": 5, "sha256": sha256_hex(b"wrong"), "exec": false}),
        file_entry("execwrong.txt", b"exec", true),
        file_entry("linkdir/x.txt", b"x", false),
        file_entry("sym.txt", b"good", false),
    ];
    let list = json!({"source": "src1", "files": files, "links": []});
    write_list(&root, STAGE, &list);
    super::guest_support::synced(&root, "src1", "done", &[]);
    (temp, root)
}

#[tokio::test]
async fn compare_checks_type_size_hash_exec_and_links_on_the_path() {
    let _limits = patient_limits().await;
    let (_temp, root) = compare_fixture();
    let result = ok(&root, json!({"op": "compare", "stage": STAGE}));
    assert_eq!(result, json!({"need": [1, 2, 3, 4, 5, 6]}));

    super::guest_support::synced(&root, "src2", "done", &[]);
    let result = ok(&root, json!({"op": "compare", "stage": STAGE}));
    assert_eq!(result, json!({"need": [0, 1, 2, 3, 4, 5, 6]}));

    std::fs::remove_file(root.join(".pasokon/synced.json")).expect("remove synced");
    let result = ok(&root, json!({"op": "compare", "stage": STAGE}));
    assert_eq!(result, json!({"need": [0, 1, 2, 3, 4, 5, 6]}));
}

#[tokio::test]
async fn unpack_restores_needed_files_from_a_stream_across_parts() {
    let _limits = patient_limits().await;
    let temp = TempDir::new().expect("temp");
    let root = temp.path().join("workspace");
    std::fs::create_dir_all(&root).expect("root");
    let files = vec![
        file_entry("a.txt", b"hello", false),
        file_entry("b.txt", b"world!", false),
    ];
    write_list(
        &root,
        STAGE,
        &json!({"source": "s", "files": files, "links": []}),
    );
    let stream = compress(&[b"world!"]);
    write_parts(&root, STAGE, &stream, 3);
    let result = ok(&root, json!({"op": "unpack", "stage": STAGE, "need": [1]}));
    assert_eq!(result, json!({}));
    let stage = stage_dir(&root, STAGE);
    assert!(!stage.join("files/0").exists());
    assert_eq!(
        std::fs::read(stage.join("files/1")).expect("file"),
        b"world!"
    );
    assert_eq!(mode(&stage.join("files/1")), 0o600);
}

#[tokio::test]
async fn unpack_refuses_damaged_cut_or_mismatched_streams() {
    let _limits = patient_limits().await;
    let temp = TempDir::new().expect("temp");
    let root = temp.path().join("workspace");
    std::fs::create_dir_all(&root).expect("root");
    let good = compress(&[b"hello"]);
    let files = vec![file_entry("a.txt", b"hello", false)];
    let list = json!({"source": "s", "files": files, "links": []});

    let mut flipped = good.clone();
    let middle = flipped.len() / 2;
    flipped[middle] ^= 1;
    write_list(&root, STAGE, &list);
    write_parts(&root, STAGE, &flipped, flipped.len());
    assert_eq!(
        err(&root, json!({"op": "unpack", "stage": STAGE, "need": [0]})),
        "damaged"
    );

    let cut = &good[..good.len() - 4];
    std::fs::remove_dir_all(stage_dir(&root, STAGE)).expect("reset stage");
    write_list(&root, STAGE, &list);
    write_parts(&root, STAGE, cut, cut.len());
    assert_eq!(
        err(&root, json!({"op": "unpack", "stage": STAGE, "need": [0]})),
        "damaged"
    );

    std::fs::remove_dir_all(stage_dir(&root, STAGE)).expect("reset stage");
    write_list(&root, STAGE, &list);
    write_parts(&root, STAGE, &good, good.len());
    std::fs::write(stage_dir(&root, STAGE).join("parts/0001"), b"extra").expect("extra");
    assert_eq!(
        err(&root, json!({"op": "unpack", "stage": STAGE, "need": [0]})),
        "damaged"
    );

    std::fs::remove_dir_all(stage_dir(&root, STAGE)).expect("reset stage");
    let wrong =
        json!({"source": "s", "files": [file_entry("a.txt", b"other", false)], "links": []});
    write_list(&root, STAGE, &wrong);
    write_parts(&root, STAGE, &good, good.len());
    assert_eq!(
        err(&root, json!({"op": "unpack", "stage": STAGE, "need": [0]})),
        "damaged"
    );

    std::fs::remove_dir_all(stage_dir(&root, STAGE)).expect("reset stage");
    write_list(&root, STAGE, &list);
    write_parts(&root, STAGE, &good, good.len());
    for need in [
        json!([1]),
        json!([0, 0]),
        json!([0.5]),
        json!(["0"]),
        json!("x"),
    ] {
        assert_eq!(
            err(&root, json!({"op": "unpack", "stage": STAGE, "need": need})),
            "damaged"
        );
    }
}
