use std::fs;
use std::sync::Arc;
use std::time::Duration;

use super::support::{self, assert_error, quoted, wait_for_file_text, wait_for_path};
use crate::http;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_hand_back_while_pbpaste_runs_stops_the_send() {
    let h = support::start().await;
    let (id, epoch) = h.controlled("Desk").await;
    let started = h.path("read-started");
    let go = h.path("read-go");
    h.set_read_script(&format!(
        ": > {}\nwhile [ ! -f {} ]; do /bin/sleep 0.02; done\nprintf 'secret mac text'",
        quoted(&started),
        quoted(&go)
    ));
    let port = h.port();
    let headers = h.op_headers();
    let target = format!("/v1/operator/spaces/{id}/clipboard/send");
    let task =
        tokio::spawn(async move { http::request(port, "POST", &target, &headers, b"{}").await });
    wait_for_path(&started).await;
    let response = h.hand_back(id, epoch).await;
    assert_eq!(response.status, 200, "hand back: {}", response.text());
    fs::write(&go, b"go").expect("go file");
    let response = task.await.expect("send task");
    assert_error(&response, 409, "stale_lease", "The lease has changed.");
    assert_eq!(h.front.state.clipboard_sets().len(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_hand_back_while_get_clipboard_runs_leaves_the_mac_alone() {
    let h = support::start().await;
    let (id, epoch) = h.controlled("Desk").await;
    h.front.state.set_clipboard_content(Some("desktop text"));
    let dest = h.path("dest.txt");
    let marker = h.path("write-started");
    h.set_write_script(&format!(
        ": > {}\n/bin/cat > {}",
        quoted(&marker),
        quoted(&dest)
    ));
    let gate = h.front.state.hold_next_clipboard_get();
    let port = h.port();
    let headers = h.op_headers();
    let target = format!("/v1/operator/spaces/{id}/clipboard/fetch");
    let task =
        tokio::spawn(async move { http::request(port, "POST", &target, &headers, b"{}").await });
    h.front
        .state
        .wait(|state| (state.clipboard_get_count() >= 1).then_some(()))
        .await;
    let response = h.hand_back(id, epoch).await;
    assert_eq!(response.status, 200, "hand back: {}", response.text());
    gate.notify_one();
    let response = task.await.expect("fetch task");
    assert_error(&response, 409, "stale_lease", "The lease has changed.");
    assert!(!marker.exists());
    assert!(!dest.exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_send_keeps_going_when_the_caller_goes_away() {
    let h = support::start().await;
    let (id, _epoch) = h.controlled("Desk").await;
    let started = h.path("read-started");
    let go = h.path("read-go");
    h.set_read_script(&format!(
        ": > {}\nwhile [ ! -f {} ]; do /bin/sleep 0.02; done\nprintf 'caller gone send'",
        quoted(&started),
        quoted(&go)
    ));
    let headers = h.op_headers();
    let target = format!("/v1/operator/spaces/{id}/clipboard/send");
    let bytes = http::encode("POST", &target, &headers, b"{}");
    let stream = http::open_and_send(h.port(), &bytes).await;
    wait_for_path(&started).await;
    drop(stream);
    fs::write(&go, b"go").expect("go file");
    h.front
        .state
        .wait(|state| {
            (state.clipboard_content().as_deref() == Some("caller gone send")).then_some(())
        })
        .await;
    assert_eq!(
        h.front.state.clipboard_content().as_deref(),
        Some("caller gone send")
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_fetch_keeps_going_when_the_caller_goes_away() {
    let h = support::start().await;
    let (id, _epoch) = h.controlled("Desk").await;
    h.front
        .state
        .set_clipboard_content(Some("caller gone fetch"));
    let dest = h.path("dest.txt");
    h.set_write_script(&format!("/bin/cat > {}", quoted(&dest)));
    let gate = h.front.state.hold_next_clipboard_get();
    let headers = h.op_headers();
    let target = format!("/v1/operator/spaces/{id}/clipboard/fetch");
    let bytes = http::encode("POST", &target, &headers, b"{}");
    let stream = http::open_and_send(h.port(), &bytes).await;
    h.front
        .state
        .wait(|state| (state.clipboard_get_count() >= 1).then_some(()))
        .await;
    drop(stream);
    gate.notify_one();
    wait_for_file_text(&dest, "caller gone fetch").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_hand_back_waits_for_a_send_that_is_setting_the_desktop() {
    let h = Arc::new(support::start().await);
    let (id, epoch) = h.controlled("Desk").await;
    h.set_read_script("printf 'mac text'");
    let gate = h.front.state.hold_next_clipboard_set();
    let sender = Arc::clone(&h);
    let send = tokio::spawn(async move { sender.send(id).await });
    h.front
        .state
        .wait(|state| (state.clipboard_sets().len() == 1).then_some(()))
        .await;
    let person = Arc::clone(&h);
    let hand_back = tokio::spawn(async move { person.hand_back(id, epoch).await });
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!hand_back.is_finished(), "the hand back did not wait");
    gate.notify_one();
    let response = send.await.expect("send task");
    assert_eq!(response.status, 200, "send: {}", response.text());
    let response = hand_back.await.expect("hand back task");
    assert_eq!(response.status, 200, "hand back: {}", response.text());
}
