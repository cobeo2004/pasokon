use std::path::Path;

use serde_json::json;

use super::{parse_stdout, run};
use crate::browser::server::base;

async fn ok_json(home: &Path, cwd: &Path, space: &str, args: &[&str]) -> serde_json::Value {
    let mut full = vec!["--space", space];
    full.extend_from_slice(args);
    let output = run(home, cwd, &full, None).await;
    assert_eq!(
        output.status.code(),
        Some(0),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    parse_stdout(&output)
}

pub(super) async fn run_browser(home: &Path, cwd: &Path, space: &str) {
    let base = base();
    let url = format!("{base}/");
    let opened = ok_json(home, cwd, space, &["browser-open", &url, "--json"]).await;
    let tab = opened["tabId"].as_str().expect("tab id").to_string();
    assert_eq!(opened["title"], "Page One");

    let state = ok_json(
        home,
        cwd,
        space,
        &["browser-state", "--tab", &tab, "--json"],
    )
    .await;
    assert_eq!(state["page"]["title"], "Page One");
    let text = state["page"]["text"].as_str().unwrap_or("");
    assert!(text.contains("Page one"), "{text}");

    ok_json(
        home,
        cwd,
        space,
        &[
            "browser-type",
            "hello cli",
            "--selector",
            "#field",
            "--tab",
            &tab,
            "--json",
        ],
    )
    .await;

    let clicked = ok_json(
        home,
        cwd,
        space,
        &[
            "browser-click",
            "--selector",
            "#go",
            "--tab",
            &tab,
            "--json",
        ],
    )
    .await;
    assert!(
        clicked["x"].is_number() && clicked["y"].is_number(),
        "{clicked}"
    );

    let evaluated = ok_json(
        home,
        cwd,
        space,
        &[
            "browser-eval",
            "document.querySelector('#field').value + '|' \
             + document.getElementById('out').textContent",
            "--tab",
            &tab,
            "--json",
        ],
    )
    .await;
    assert_eq!(evaluated, json!({"value": "hello cli|clicked"}));
}
