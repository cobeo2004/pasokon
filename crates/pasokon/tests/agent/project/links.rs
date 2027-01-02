use std::path::Path;

use serde_json::json;

use super::limits_guard::patient_limits;
use super::support::{self, setup};

#[tokio::test]
async fn links_inside_are_kept_and_outside_or_absolute_are_skipped() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let outside = desk.harness.dir.path().join("outside.txt");
    std::fs::write(&outside, b"outside-only-content").expect("outside");
    desk.host_write("real.txt", b"real");
    desk.host_write("dir/inside.txt", b"inside");
    desk.host_symlink("good.txt", "real.txt");
    desk.host_symlink("dir/up.txt", "../real.txt");
    desk.host_symlink("dirlink", "dir");
    desk.host_symlink("escape.txt", "../outside.txt");
    desk.host_symlink("abs.txt", outside.to_str().expect("utf8 path"));
    desk.host_symlink("dir/escape", "../../outside.txt");
    let host = desk.host.to_str().expect("host utf8");
    let abs_inside = desk.host.join("real.txt");
    desk.host_symlink("abs_inside", abs_inside.to_str().expect("abs"));
    desk.host_symlink("absdir", host);

    let result = desk.sync_ok().await;
    assert_eq!(result["files"], json!(2));
    assert_eq!(result["skippedLinks"], json!(5));
    assert_eq!(
        std::fs::read_link(desk.guest_path("good.txt")).expect("good link"),
        Path::new("real.txt")
    );
    assert_eq!(
        std::fs::read_link(desk.guest_path("dir/up.txt")).expect("up link"),
        Path::new("../real.txt")
    );
    assert_eq!(
        std::fs::read_link(desk.guest_path("dirlink")).expect("dir link"),
        Path::new("dir")
    );
    assert_eq!(desk.guest_read("good.txt"), b"real");
    for skipped in [
        "escape.txt",
        "abs.txt",
        "dir/escape",
        "abs_inside",
        "absdir",
    ] {
        assert!(!desk.guest_exists(skipped), "{skipped}");
    }
    let tree = support::snapshot(&desk.guest);
    assert!(
        !tree
            .values()
            .any(|value| value.contains("outside-only-content")),
        "outside content reached the guest"
    );
}

#[tokio::test]
async fn a_link_in_place_of_a_folder_during_the_sync_is_not_followed() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    let outside = desk.harness.dir.path().join("outside");
    std::fs::create_dir_all(&outside).expect("outside dir");
    std::fs::write(outside.join("secret.txt"), b"outside-secret").expect("outside file");
    desk.host_write("ok.txt", b"ok");
    desk.host_write("sub/inside.txt", b"inside");
    let sub = desk.host.join("sub");
    let outside_clone = outside.clone();
    let sub_clone = sub.clone();
    let hook_path = sub.join("inside.txt");
    let hook_key = hook_path.to_str().expect("utf8").to_string();
    desk.harness.server.set_host_open_hook(&hook_key, move || {
        let _ = std::fs::remove_dir_all(&sub_clone);
        std::os::unix::fs::symlink(&outside_clone, &sub_clone).expect("swap to link");
    });
    let result = desk.sync_ok().await;
    assert_eq!(result["files"], json!(1));
    assert_eq!(result["skippedLinks"], json!(1));
    assert_eq!(desk.guest_read("ok.txt"), b"ok");
    assert!(!desk.guest_exists("sub"));
    assert!(
        outside.join("secret.txt").exists(),
        "outside folder untouched"
    );
    assert_eq!(
        std::fs::read(outside.join("secret.txt")).expect("outside read"),
        b"outside-secret"
    );
}

#[tokio::test]
async fn symlinks_to_directories_inside_are_kept_without_descending() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("dir/file.txt", b"data");
    desk.host_symlink("folder-link", "dir");
    let result = desk.sync_ok().await;
    assert_eq!(result["files"], json!(1));
    assert_eq!(result["skippedLinks"], json!(0));
    assert_eq!(
        std::fs::read_link(desk.guest_path("folder-link")).expect("link"),
        Path::new("dir")
    );
    assert_eq!(desk.guest_read("dir/file.txt"), b"data");
}
