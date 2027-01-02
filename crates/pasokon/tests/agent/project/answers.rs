use std::time::Duration;

use serde_json::{Value, json};

use super::limits_guard::patient_limits;
use super::support::{expect_error, expect_sync_failed, setup};

#[tokio::test]
async fn wrong_compare_answers_are_refused_and_change_nothing() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("a.txt", b"a");
    desk.host_write("b.txt", b"b");
    desk.sync_ok().await;
    let before = desk.snapshot();
    let bad_answers: Vec<Value> = vec![
        json!({"ok": true, "result": {"need": [2]}}),
        json!({"ok": true, "result": {"need": [1, 0]}}),
        json!({"ok": true, "result": {"need": [0, 0]}}),
        json!({"ok": true, "result": {"need": [0.5]}}),
        json!({"ok": true, "result": {"need": ["0"]}}),
        json!({"ok": true, "result": {"need": [-1]}}),
        json!({"ok": true, "result": {"need": [true]}}),
        json!({"ok": true, "result": {"need": [0], "extra": 1}}),
        json!({"ok": true, "result": {"need": "0"}}),
        json!({"ok": true, "result": {}}),
        json!({"ok": true}),
        json!({"ok": "yes", "result": {"need": []}}),
        json!({"ok": false, "error": "something-else"}),
    ];
    for answer in bad_answers {
        desk.fake.answer_op("compare", answer);
        let response = desk.sync().await;
        expect_error(
            &response,
            500,
            "backend_failed",
            "The desktop could not do that.",
        );
        crate::support::wait_until(
            || async { (desk.snapshot() == before).then_some(()) },
            Duration::from_secs(20),
        )
        .await;
    }
}

#[tokio::test]
async fn a_damaged_or_cut_part_is_damaged() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("a.txt", b"old");
    desk.sync_ok().await;
    let before = desk.snapshot();
    let payload: Vec<u8> = (0..200_000).map(|i| (i * 31 % 251) as u8).collect();
    desk.host_write("a.txt", &payload);
    for mode in [
        super::fake_desktop::Corrupt::Flip,
        super::fake_desktop::Corrupt::Truncate,
    ] {
        desk.fake.corrupt_parts(Some(mode));
        let response = desk.sync().await;
        expect_sync_failed(&response, "The copy arrived damaged. Try again.");
        crate::support::wait_until(
            || async { (desk.snapshot() == before).then_some(()) },
            Duration::from_secs(20),
        )
        .await;
        assert_eq!(desk.guest_read("a.txt"), b"old");
    }
    desk.fake.corrupt_parts(None);
    let result = desk.sync_ok().await;
    assert_eq!(result["changed"], json!(1));
    assert_eq!(desk.guest_read("a.txt"), payload);
}

#[tokio::test]
async fn a_computer_without_python3_says_so() {
    let _limits = patient_limits().await;
    let desk = setup().await;
    desk.host_write("a.txt", b"a");
    desk.fake.set_missing_python();
    let response = desk.sync().await;
    expect_sync_failed(
        &response,
        "This computer has no python3, which a sync needs.",
    );
    assert!(desk.snapshot().is_empty());
    assert!(!desk.guest_exists(".pasokon"));
}
