use std::fs;
use std::process::Command;

use pasokon_core::Private;

use super::support::{self, quoted};

const MARKER: &str = "CLIPBOARD_PRIVATE_MARKER_5e2d";

#[test]
fn clipboard_text_never_reaches_a_log_an_error_or_debug() {
    if std::env::var_os("PASOKON_CLIPBOARD_PRIVACY_CHILD").is_some() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("runtime");
        runtime.block_on(child_body());
        return;
    }
    let executable = std::env::current_exe().expect("current test binary");
    let output = Command::new(executable)
        .arg("--exact")
        .arg("clipboard::privacy::clipboard_text_never_reaches_a_log_an_error_or_debug")
        .arg("--nocapture")
        .env("PASOKON_CLIPBOARD_PRIVACY_CHILD", "1")
        .output()
        .expect("run child test");
    assert!(
        output.status.success(),
        "child failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!String::from_utf8_lossy(&output.stdout).contains(MARKER));
    assert!(!String::from_utf8_lossy(&output.stderr).contains(MARKER));
}

async fn child_body() {
    let h = support::start().await;
    let (id, _epoch) = h.controlled("Desk").await;
    let source = h.path("source.txt");
    fs::write(&source, format!("mac {MARKER}")).expect("source");
    h.set_read_script(&format!("/bin/cat {}", quoted(&source)));
    let dest = h.path("dest.txt");
    h.set_write_script(&format!("/bin/cat > {}", quoted(&dest)));

    let sent = h.send(id).await;
    assert_eq!(sent.status, 200, "send: {}", sent.text());
    assert!(!sent.text().contains(MARKER));
    let expected = format!("mac {MARKER}");
    assert_eq!(
        h.front.state.clipboard_content().as_deref(),
        Some(expected.as_str())
    );

    h.front
        .state
        .set_clipboard_content(Some(&format!("desktop {MARKER}")));
    let fetched = h.fetch(id).await;
    assert_eq!(fetched.status, 200, "fetch: {}", fetched.text());
    assert!(!fetched.text().contains(MARKER));
    assert_eq!(
        fs::read_to_string(&dest).expect("dest"),
        format!("desktop {MARKER}")
    );

    h.front
        .state
        .set_clipboard_content(Some(&format!("{{\\rtf1 {MARKER}}}")));
    let refused = h.fetch(id).await;
    assert_eq!(refused.status, 400, "refused: {}", refused.text());
    assert!(!refused.text().contains(MARKER));

    let private = Private::new(MARKER);
    assert!(!format!("{private:?}").contains(MARKER));
}
