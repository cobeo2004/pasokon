use serde_json::json;

use super::limits_guard::patient_limits;
use super::support::{self, setup};

fn sorted_names(listing: &serde_json::Value) -> Vec<String> {
    listing
        .as_array()
        .expect("array")
        .iter()
        .map(|value| value.as_str().expect("string").to_string())
        .collect()
}

#[tokio::test]
async fn gitignore_rules_apply_with_and_without_a_git_folder() {
    let _limits = patient_limits().await;
    for with_git in [false, true] {
        let desk = setup().await;
        desk.host_write(".gitignore", b"*.tmp\n*.log\n!keep.log\nbuild/\n");
        desk.host_write("main.txt", b"main");
        desk.host_write("skip.tmp", b"temp");
        desk.host_write("drop.log", b"log");
        desk.host_write("keep.log", b"kept");
        desk.host_write("build/out.txt", b"built");
        desk.host_write("nested/.gitignore", b"local.tmp\n");
        desk.host_write("nested/local.tmp", b"local");
        desk.host_write("nested/visible.txt", b"visible");
        if with_git {
            desk.host_write(".git/config", b"[core]\n");
            desk.host_write(".git/info/exclude", b"excluded.txt\n");
            desk.host_write("excluded.txt", b"excluded");
            desk.host_write(".git/objects/ab/cdef", b"object");
        }
        let result = desk.sync_ok().await;
        assert_eq!(result["skippedSecrets"], json!([]));
        let guest = support::snapshot(&desk.guest);
        let mut names: Vec<String> = guest
            .keys()
            .filter(|key| !key.starts_with(".pasokon"))
            .cloned()
            .collect();
        names.sort();
        assert_eq!(
            names,
            vec![
                ".gitignore",
                "keep.log",
                "main.txt",
                "nested",
                "nested/.gitignore",
                "nested/visible.txt",
            ],
            "with_git={with_git}"
        );
        assert!(!desk.guest_exists(".git"));
        assert!(!desk.guest_exists("skip.tmp"));
        assert!(!desk.guest_exists("drop.log"));
        assert!(!desk.guest_exists("build"));
        assert!(!desk.guest_exists("nested/local.tmp"));
        if with_git {
            assert!(!desk.guest_exists("excluded.txt"));
        }
    }
}

#[tokio::test]
async fn dot_git_as_a_file_is_never_copied() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write(".git", b"gitdir: elsewhere\n");
    desk.host_write("keep.txt", b"keep");
    let result = desk.sync_ok().await;
    assert_eq!(result["files"], json!(1));
    assert!(!desk.guest_exists(".git"));
    assert_eq!(desk.guest_read("keep.txt"), b"keep");
}

#[tokio::test]
async fn negation_rules_never_let_secrets_or_git_through() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write(
        ".gitignore",
        b"!.env\n!.env.local\n!id_rsa\n!.git\n!key.pem\n",
    );
    desk.host_write(".env", b"TOKEN=secret");
    desk.host_write(".env.local", b"LOCAL=secret");
    desk.host_write("id_rsa", b"private");
    desk.host_write("key.pem", b"key");
    desk.host_write("keep.txt", b"keep");
    let result = desk.sync_ok().await;
    assert_eq!(
        result["skippedSecrets"],
        json!([".env", ".env.local", "id_rsa", "key.pem"])
    );
    assert_eq!(result["files"], json!(2));
    assert_eq!(desk.guest_read("keep.txt"), b"keep");
    assert_eq!(
        desk.guest_read(".gitignore"),
        b"!.env\n!.env.local\n!id_rsa\n!.git\n!key.pem\n"
    );
    for name in [".env", ".env.local", "id_rsa", "key.pem"] {
        assert!(!desk.guest_exists(name), "{name}");
    }
}

#[tokio::test]
async fn ignored_secret_files_are_still_named_and_not_copied() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write(".gitignore", b".env\n.env.example\nignored/\n.ssh/\n");
    desk.host_write(".env", b"TOKEN=1");
    desk.host_write(".env.example", b"TOKEN=");
    desk.host_write("ignored/.env", b"TOKEN=2");
    desk.host_write("ignored/note.txt", b"note");
    desk.host_write(".ssh/config", b"config");
    desk.host_write("main.txt", b"main");
    let result = desk.sync_ok().await;
    assert_eq!(
        result["skippedSecrets"],
        json!([".env", ".env.example", ".ssh"])
    );
    assert_eq!(result["files"], json!(2));
    assert!(!desk.guest_exists(".env"));
    assert!(!desk.guest_exists(".env.example"));
    assert!(!desk.guest_exists(".ssh"));
    assert!(!desk.guest_exists("ignored"));
    assert_eq!(desk.guest_read("main.txt"), b"main");
}

#[tokio::test]
async fn secret_names_are_reported_sorted_capped_and_left_out() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let mut expected = vec![
        ".env".to_string(),
        ".netrc".to_string(),
        "sub/.ssh".to_string(),
    ];
    desk.host_write(".env", b"x");
    desk.host_write(".netrc", b"x");
    desk.host_write("sub/.ssh/config", b"x");
    desk.host_write("key.pem", b"x");
    desk.host_write("sub/secret.p12", b"x");
    expected.extend(["key.pem".to_string(), "sub/secret.p12".to_string()]);
    let result = desk.sync_ok().await;
    let got = sorted_names(&result["skippedSecrets"]);
    expected.sort();
    assert_eq!(got, expected);
    assert!(!desk.guest_exists(".env"));
    assert!(!desk.guest_exists(".netrc"));
    assert!(!desk.guest_exists("sub/.ssh"));
    assert!(!desk.guest_exists("key.pem"));
    assert!(!desk.guest_exists("sub/secret.p12"));

    let desk = setup().await;
    desk.host_write(".gitignore", b"*.pem\n");
    for index in 0..55 {
        desk.host_write(&format!("s{index:02}.pem"), b"x");
    }
    desk.host_write("keep.txt", b"keep");
    let result = desk.sync_ok().await;
    let got = sorted_names(&result["skippedSecrets"]);
    assert_eq!(got.len(), 50);
    let wanted: Vec<String> = (0..50).map(|index| format!("s{index:02}.pem")).collect();
    assert_eq!(got, wanted);
    assert_eq!(result["files"], json!(2));
    assert!(!desk.guest_exists("s00.pem"));
}

#[tokio::test]
async fn hidden_names_and_folders_are_left_out() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("node_modules/pkg/index.js", b"module");
    desk.host_write("sub/target/out.bin", b"built");
    desk.host_write(".pasokon/thing", b"ignored");
    desk.host_write("target", b"file named target stays");
    desk.host_write("keep.txt", b"keep");
    let result = desk.sync_ok().await;
    assert_eq!(result["files"], json!(2));
    assert_eq!(result["skippedSecrets"], json!([]));
    assert_eq!(desk.guest_read("keep.txt"), b"keep");
    assert_eq!(desk.guest_read("target"), b"file named target stays");
    assert!(!desk.guest_exists("node_modules"));
    assert!(!desk.guest_exists("sub"));
    assert!(!desk.guest_exists(".pasokon/stage"));
}
