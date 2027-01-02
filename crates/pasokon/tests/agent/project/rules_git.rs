use serde_json::json;

use super::limits_guard::patient_limits;
use super::support::{expect_sync_failed, set_mode, setup};

#[tokio::test]
async fn rules_match_other_letter_cases_and_unicode_forms_as_git_on_a_mac_does() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write(
        ".gitignore",
        "secrets.json\nprivate/\ncl\u{e9}.txt\n".as_bytes(),
    );
    desk.host_write("Secrets.json", b"secret");
    desk.host_write("Private/a.txt", b"secret");
    desk.host_write("cle\u{301}.txt", b"secret");
    desk.host_write("cafe\u{301}.txt", b"keep");
    let result = desk.sync_ok().await;
    assert_eq!(result["files"], json!(2));
    assert!(!desk.guest_exists("Secrets.json"));
    assert!(!desk.guest_exists("Private"));
    assert!(!desk.guest_exists("cle\u{301}.txt"));
    assert_eq!(desk.guest_read("cafe\u{301}.txt"), b"keep");
}

#[tokio::test]
async fn rules_above_the_repository_do_not_count_and_rules_inside_it_do() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let above = desk.host.parent().expect("parent").join(".gitignore");
    std::fs::write(above, b"*\n").expect("rules above");
    desk.host_write(".git/info/exclude", b"own.txt\n");
    desk.host_write("own.txt", b"own");
    desk.host_write("a.txt", b"a");
    let result = desk.sync_ok().await;
    assert_eq!(result["files"], json!(1));
    assert_eq!(desk.guest_read("a.txt"), b"a");
}

#[tokio::test]
async fn a_worktree_uses_the_exclude_file_of_its_repository() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let main = desk.host.parent().expect("parent").join("main/.git");
    std::fs::create_dir_all(main.join("worktrees/w")).expect("worktree");
    std::fs::create_dir_all(main.join("info")).expect("info");
    std::fs::write(main.join("worktrees/w/commondir"), b"../..\n").expect("commondir");
    std::fs::write(main.join("info/exclude"), b"own.txt\n").expect("exclude");
    let line = format!("gitdir: {}\n", main.join("worktrees/w").display());
    desk.host_write(".git", line.as_bytes());
    desk.host_write("own.txt", b"own");
    desk.host_write("a.txt", b"a");
    let result = desk.sync_ok().await;
    assert_eq!(result["files"], json!(1));
    assert!(!desk.guest_exists("own.txt"));
}

#[tokio::test]
async fn a_rule_file_that_cannot_be_read_stops_the_sync_and_an_odd_one_has_no_rules() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("sub/a.txt", b"a");
    desk.host_symlink("sub/.gitignore", "/dev/zero");
    assert_eq!(desk.sync_ok().await["files"], json!(1));
    desk.host_write(".gitignore", b"a.txt\n");
    set_mode(&desk.host.join(".gitignore"), 0o000);
    let before = desk.fake.starts();
    expect_sync_failed(
        &desk.sync().await,
        "A .gitignore of this project could not be read, so nothing was copied.",
    );
    assert_eq!(desk.fake.starts(), before);
}

#[tokio::test]
async fn a_workspace_that_became_a_file_is_refused_and_removes_nothing() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("a.txt", b"a");
    desk.sync_ok().await;
    std::fs::remove_dir_all(&desk.host).expect("remove host");
    std::fs::write(&desk.host, b"file").expect("host file");
    assert_eq!(desk.sync().await.status, 403);
    assert_eq!(desk.guest_read("a.txt"), b"a");
}
