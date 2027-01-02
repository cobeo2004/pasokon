use std::io::Write as _;

use pasokon_core::Limits;
use serde_json::json;

use super::limits_guard::patient_limits;
use super::support::{expect_error, setup};

#[tokio::test]
async fn too_many_files_is_refused_before_any_desktop_request() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.set_limits(Limits {
        sync_max_files: 2,
        ..Limits::default()
    });
    desk.host_write("a.txt", b"a");
    desk.host_write("b.txt", b"b");
    desk.host_write("c.txt", b"c");
    let before = desk.snapshot();
    let response = desk.sync().await;
    expect_error(
        &response,
        413,
        "sync_too_large",
        "This project has 3 files and 1 MB. The limit is 2 files and 100 MB.",
    );
    assert_eq!(desk.fake.starts(), 0, "no guest process may start");
    assert!(desk.fake.uploaded_paths().is_empty(), "nothing uploaded");
    assert_eq!(desk.snapshot(), before);
}

#[tokio::test]
async fn too_many_bytes_is_refused_before_any_desktop_request() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.set_limits(Limits {
        sync_max_files: 100,
        sync_max_bytes: 1_048_576,
        ..Limits::default()
    });
    desk.host_write("big.bin", &vec![0u8; 1_048_577]);
    let response = desk.sync().await;
    expect_error(
        &response,
        413,
        "sync_too_large",
        "This project has 1 files and 2 MB. The limit is 100 files and 1 MB.",
    );
    assert_eq!(desk.fake.starts(), 0);
    assert!(desk.fake.uploaded_paths().is_empty());
}

#[tokio::test]
async fn a_file_that_grows_while_reading_hits_the_running_limit() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.set_limits(Limits {
        sync_max_files: 100,
        sync_max_bytes: 1_048_576,
        ..Limits::default()
    });
    desk.host_write("grow.bin", &vec![b'a'; 1_048_000]);
    let path = desk.host.join("grow.bin");
    let hook_path = path.to_str().expect("utf8").to_string();
    desk.harness.server.set_host_open_hook(&hook_path, move || {
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .expect("append");
        file.write_all(&vec![b'b'; 1000]).expect("grow");
    });
    let response = desk.sync().await;
    expect_error(
        &response,
        413,
        "sync_too_large",
        "This project has 1 files and 2 MB. The limit is 100 files and 1 MB.",
    );
    assert_eq!(desk.fake.starts(), 0);
    assert!(desk.fake.uploaded_paths().is_empty());
}

#[tokio::test]
async fn a_project_at_the_limits_is_accepted() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.set_limits(Limits {
        sync_max_files: 2,
        sync_max_bytes: 1_048_576,
        ..Limits::default()
    });
    desk.host_write("a.bin", &vec![1u8; 500_000]);
    desk.host_write("b.bin", &vec![2u8; 548_576]);
    let result = desk.sync_ok().await;
    assert_eq!(result["files"], json!(2));
    assert_eq!(result["bytes"], json!(1_048_576));
}
