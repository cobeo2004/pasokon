use std::fs;
use std::time::{Duration, Instant};

use super::support::{self, assert_error, quoted};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn missing_tools_fail_with_the_fixed_messages() {
    let h = support::start().await;
    let (id, _epoch) = h.controlled("Desk").await;
    fs::remove_file(&h.read_tool).expect("remove read tool");
    let response = h.send(id).await;
    assert_error(
        &response,
        500,
        "backend_failed",
        "Your clipboard could not be read.",
    );

    h.front
        .state
        .set_clipboard_content(Some("from the desktop"));
    fs::remove_file(&h.write_tool).expect("remove write tool");
    let response = h.fetch(id).await;
    assert_error(
        &response,
        500,
        "backend_failed",
        "Your clipboard could not be changed.",
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn failing_tools_fail_with_the_fixed_messages() {
    let h = support::start().await;
    let (id, _epoch) = h.controlled("Desk").await;
    h.set_read_script("printf 'text'\nexit 1");
    let response = h.send(id).await;
    assert_error(
        &response,
        500,
        "backend_failed",
        "Your clipboard could not be read.",
    );
    assert_eq!(h.front.state.clipboard_sets().len(), 0);

    h.front.state.set_clipboard_content(Some("text"));
    h.set_write_script("exit 1");
    let response = h.fetch(id).await;
    assert_error(
        &response,
        500,
        "backend_failed",
        "Your clipboard could not be changed.",
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hanging_tools_hit_their_limit_and_send_nothing() {
    let limit = Duration::from_millis(250);
    let h = support::start_with_limit(limit).await;
    let (id, _epoch) = h.controlled("Desk").await;
    h.set_read_script("/bin/sleep 30");
    let started = Instant::now();
    let response = h.send(id).await;
    assert!(started.elapsed() < Duration::from_secs(3), "took too long");
    assert_error(
        &response,
        500,
        "backend_failed",
        "Your clipboard could not be read.",
    );
    assert_eq!(h.front.state.clipboard_sets().len(), 0);

    h.front.state.set_clipboard_content(Some("text"));
    let dest = h.path("dest.txt");
    h.set_write_script(&format!("/bin/sleep 30\n/bin/cat > {}", quoted(&dest)));
    let started = Instant::now();
    let response = h.fetch(id).await;
    assert!(started.elapsed() < Duration::from_secs(3), "took too long");
    assert_error(
        &response,
        500,
        "backend_failed",
        "Your clipboard could not be changed.",
    );
    assert!(!dest.exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn flooding_read_tool_is_cut_at_the_limit() {
    let h = support::start().await;
    let (id, _epoch) = h.controlled("Desk").await;
    h.set_read_script("while :; do printf 'aaaaaaaaaaaaaaaa'; done");
    let started = Instant::now();
    let response = h.send(id).await;
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "flood was not cut"
    );
    assert_error(
        &response,
        413,
        "file_too_large",
        "The clipboard holds more than 1 MB of text.",
    );
    assert_eq!(h.front.state.clipboard_sets().len(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn tools_get_a_utf8_locale_and_no_inherited_environment() {
    let h = support::start().await;
    let (id, _epoch) = h.controlled("Desk").await;
    h.set_read_script("printf 'LC_ALL=%s HOME=%s' \"$LC_ALL\" \"${HOME-unset}\"");
    let response = h.send(id).await;
    assert_eq!(response.status, 200, "send: {}", response.text());
    assert_eq!(
        h.front.state.clipboard_content().as_deref(),
        Some("LC_ALL=en_US.UTF-8 HOME=unset")
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_write_tool_gets_the_same_environment() {
    let h = support::start().await;
    let (id, _epoch) = h.controlled("Desk").await;
    let dest = h.path("environment.txt");
    h.front.state.set_clipboard_content(Some("text"));
    h.set_write_script(&format!(
        "/bin/cat > /dev/null\nprintf 'LC_ALL=%s HOME=%s' \"$LC_ALL\" \"${{HOME-unset}}\" > {}",
        quoted(&dest)
    ));
    let response = h.fetch(id).await;
    assert_eq!(response.status, 200, "fetch: {}", response.text());
    assert_eq!(
        fs::read_to_string(&dest).expect("environment"),
        "LC_ALL=en_US.UTF-8 HOME=unset"
    );
}
