use std::os::unix::fs::PermissionsExt;

use base64::Engine as _;
use serde_json::json;

use super::harness;
use super::support::{Env, parse_stdout_json, stderr_text, stdout_text};

fn mode(path: &std::path::Path) -> u32 {
    std::fs::metadata(path)
        .expect("metadata")
        .permissions()
        .mode()
        & 0o777
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn screenshot_writes_overwrites_and_reports_both_modes() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let env = Env::new();
    env.write_harness(&harness);
    let space = id.to_string();

    let direct = harness.tool_id("screenshot", id, json!({})).await;
    assert_eq!(direct.status, 200, "{}", direct.text());
    let expected = direct.json()["result"].clone();
    let expected_bytes = base64::engine::general_purpose::STANDARD
        .decode(expected["image"].as_str().expect("image"))
        .expect("decode image");

    let target = env.temp.path().join("shot.jpg");
    std::fs::write(&target, b"old content that is longer").expect("old file");
    let output = env.run(
        &[
            "screenshot",
            "--output",
            target.to_str().expect("path"),
            "--space",
            &space,
        ],
        &[],
        None,
    );
    assert!(output.status.success(), "{}", stderr_text(&output));
    assert!(output.stderr.is_empty());
    assert_eq!(
        stdout_text(&output),
        format!("{} ({} bytes)\n", target.display(), expected_bytes.len())
    );
    assert_eq!(std::fs::read(&target).expect("read shot"), expected_bytes);
    assert_eq!(mode(&target), 0o600);

    let both = env.temp.path().join("both.jpg");
    let output = env.run(
        &[
            "screenshot",
            "--output",
            both.to_str().expect("path"),
            "--json",
            "--space",
            &space,
        ],
        &[],
        None,
    );
    assert!(output.status.success(), "{}", stderr_text(&output));
    let value = parse_stdout_json(&output);
    assert_eq!(
        value,
        json!({
            "path": both.to_string_lossy(),
            "mimeType": expected["mimeType"],
            "width": expected["width"],
            "height": expected["height"]
        })
    );
    assert!(value.get("image").is_none());
    assert_eq!(stdout_text(&output).matches('\n').count(), 1);
    assert_eq!(std::fs::read(&both).expect("read both"), expected_bytes);

    let output = env.run(&["screenshot", "--json", "--space", &space], &[], None);
    assert!(output.status.success(), "{}", stderr_text(&output));
    assert_eq!(parse_stdout_json(&output), expected);
    assert_eq!(stdout_text(&output).matches('\n').count(), 1);

    let leftover: Vec<_> = std::fs::read_dir(env.temp.path())
        .expect("read dir")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(".pasokon-shot-"))
        .collect();
    assert!(leftover.is_empty(), "{leftover:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn screenshot_missing_folder_fails_and_no_flags_is_usage() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let env = Env::new();
    env.write_harness(&harness);
    let space = id.to_string();

    let missing = env.temp.path().join("missing").join("shot.jpg");
    let output = env.run(
        &[
            "screenshot",
            "--output",
            missing.to_str().expect("path"),
            "--space",
            &space,
        ],
        &[],
        None,
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(
        stderr_text(&output),
        "pasokon: The screenshot could not be saved. (backend_failed)\n"
    );
    assert!(!missing.exists());

    let output = env.run(&["screenshot", "--space", &space], &[], None);
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(stderr_text(&output).contains("error:"));
}
