use std::fs;

use super::support::{self, ClipboardHarness, assert_error, quoted};

fn read_file_script(h: &ClipboardHarness, path: &std::path::Path) {
    h.set_read_script(&format!("/bin/cat {}", quoted(path)));
}

fn write_file_script(h: &ClipboardHarness, path: &std::path::Path) {
    h.set_write_script(&format!("/bin/cat > {}", quoted(path)));
}

fn bytes_answer(bytes: usize) -> serde_json::Value {
    serde_json::json!({"bytes": bytes as u64})
}

async fn round_trip(text: &str) {
    let h = support::start().await;
    let (id, _epoch) = h.controlled("Desk").await;
    let source = h.path("source.txt");
    fs::write(&source, text).expect("source text");
    read_file_script(&h, &source);
    let response = h.send(id).await;
    assert_eq!(response.status, 200, "send: {}", response.text());
    assert_eq!(response.json(), bytes_answer(text.len()));
    assert_eq!(h.front.state.clipboard_content().as_deref(), Some(text));

    h.front.state.set_clipboard_content(Some(text));
    let dest = h.path("dest.txt");
    write_file_script(&h, &dest);
    let response = h.fetch(id).await;
    assert_eq!(response.status, 200, "fetch: {}", response.text());
    assert_eq!(response.json(), bytes_answer(text.len()));
    assert_eq!(fs::read(&dest).expect("dest text"), text.as_bytes());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn accents_emoji_and_line_ends_move_both_ways() {
    round_trip("héllo 😀\r\nline 2\n\u{1f1f3}\u{1f1ff}\r").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn zero_byte_is_kept_as_cua_keeps_it() {
    round_trip("a\0b").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn empty_clipboard_both_ways_leaves_the_other_side_alone() {
    let h = support::start().await;
    let (id, _epoch) = h.controlled("Desk").await;
    h.set_read_script("exit 0");
    let response = h.send(id).await;
    assert_eq!(response.status, 200, "send empty: {}", response.text());
    assert_eq!(response.json(), bytes_answer(0));
    assert_eq!(h.front.state.clipboard_sets(), Vec::<String>::new());

    h.front.state.set_clipboard_content(None);
    let dest = h.path("dest.txt");
    let marker = h.path("write-started");
    h.set_write_script(&format!(
        ": > {}\n/bin/cat > {}",
        quoted(&marker),
        quoted(&dest)
    ));
    let response = h.fetch(id).await;
    assert_eq!(response.status, 200, "fetch none: {}", response.text());
    assert_eq!(response.json(), bytes_answer(0));
    assert!(!marker.exists());

    h.front.state.set_clipboard_content(Some(""));
    let response = h.fetch(id).await;
    assert_eq!(response.status, 200, "fetch empty: {}", response.text());
    assert_eq!(response.json(), bytes_answer(0));
    assert_eq!(h.front.state.clipboard_get_count(), 2);
    assert!(!marker.exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_mebibyte_moves_and_one_byte_more_is_refused_both_ways() {
    let h = support::start().await;
    let (id, _epoch) = h.controlled("Desk").await;
    let exact = "a".repeat(1024 * 1024);
    let source = h.path("exact.txt");
    fs::write(&source, &exact).expect("exact text");
    read_file_script(&h, &source);
    let response = h.send(id).await;
    assert_eq!(response.status, 200, "send 1 MiB: {}", response.text());
    assert_eq!(response.json(), bytes_answer(exact.len()));
    assert_eq!(h.front.state.clipboard_content(), Some(exact.clone()));

    h.front.state.set_clipboard_content(Some(&exact));
    let dest = h.path("exact-dest.txt");
    write_file_script(&h, &dest);
    let response = h.fetch(id).await;
    assert_eq!(response.status, 200, "fetch 1 MiB: {}", response.text());
    assert_eq!(response.json(), bytes_answer(exact.len()));
    assert_eq!(fs::read(&dest).expect("exact dest"), exact.as_bytes());

    let over = "b".repeat(1024 * 1024 + 1);
    let source = h.path("over.txt");
    fs::write(&source, &over).expect("over text");
    read_file_script(&h, &source);
    let sets = h.front.state.clipboard_sets().len();
    let response = h.send(id).await;
    assert_error(
        &response,
        413,
        "file_too_large",
        "The clipboard holds more than 1 MB of text.",
    );
    assert_eq!(h.front.state.clipboard_sets().len(), sets);

    h.front.state.set_clipboard_content(Some(&over));
    let dest = h.path("over-dest.txt");
    write_file_script(&h, &dest);
    let response = h.fetch(id).await;
    assert_error(
        &response,
        413,
        "file_too_large",
        "The clipboard holds more than 1 MB of text.",
    );
    assert!(!dest.exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn not_utf8_host_text_is_invalid_input() {
    let h = support::start().await;
    let (id, _epoch) = h.controlled("Desk").await;
    let source = h.path("bad.bin");
    fs::write(&source, [0xff, 0xfe, b'a']).expect("bad bytes");
    read_file_script(&h, &source);
    let response = h.send(id).await;
    assert_error(
        &response,
        400,
        "invalid_input",
        "Your clipboard could not be read as text.",
    );
    assert_eq!(h.front.state.clipboard_sets().len(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rtf_and_eps_starts_are_empty_for_send_and_refused_for_fetch() {
    let h = support::start().await;
    let (id, _epoch) = h.controlled("Desk").await;
    for text in ["{\\rtf1\\ansi hello}", "%!PS-Adobe-3.0"] {
        let source = h.path("fallback.txt");
        fs::write(&source, text).expect("fallback text");
        read_file_script(&h, &source);
        let response = h.send(id).await;
        assert_eq!(response.status, 200, "send {text}: {}", response.text());
        assert_eq!(response.json(), bytes_answer(0));
        assert_eq!(h.front.state.clipboard_sets().len(), 0);
    }

    let dest = h.path("dest.txt");
    let marker = h.path("write-started");
    h.set_write_script(&format!(
        ": > {}\n/bin/cat > {}",
        quoted(&marker),
        quoted(&dest)
    ));
    for text in ["{\\rtf1\\ansi hello}", "%!PS-Adobe-3.0", "%!PS only"] {
        h.front.state.set_clipboard_content(Some(text));
        let response = h.fetch(id).await;
        assert_error(
            &response,
            400,
            "invalid_input",
            "That computer's clipboard could not be copied as text.",
        );
        assert!(!marker.exists(), "write tool ran for {text}");
    }
}
