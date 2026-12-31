use serde_json::json;

use super::harness;
use super::support::{Env, parse_stdout_json, stderr_text};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn binary_and_text_roundtrip_and_fs_read_writes_raw_bytes() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let env = Env::new();
    env.write_harness(&harness);
    let space = [id.to_string()];

    let raw = vec![0u8, 1, 2, 0xff, 0xfe, 0x80, b'\n', 0];
    let output = env.run(
        &[
            "fs-write",
            "/home/cua/bin.dat",
            "--space",
            &space[0],
            "--json",
        ],
        &[],
        Some(&raw),
    );
    assert!(output.status.success(), "{}", stderr_text(&output));
    assert_eq!(parse_stdout_json(&output)["size"], raw.len());
    assert_eq!(
        harness.mock.state.file("/home/cua/bin.dat"),
        Some(raw.clone())
    );

    let output = env.run(
        &["fs-read", "/home/cua/bin.dat", "--space", &space[0]],
        &[],
        None,
    );
    assert!(output.status.success(), "{}", stderr_text(&output));
    assert_eq!(output.stdout, raw);
    assert!(output.stderr.is_empty());

    let text = "héllo 🌍\n";
    let output = env.run(
        &[
            "fs-write",
            "/home/cua/text.txt",
            "--space",
            &space[0],
            "--json",
        ],
        &[],
        Some(text.as_bytes()),
    );
    assert!(output.status.success(), "{}", stderr_text(&output));
    assert_eq!(
        harness.mock.state.file("/home/cua/text.txt"),
        Some(text.as_bytes().to_vec())
    );

    let output = env.run(
        &["fs-read", "/home/cua/text.txt", "--space", &space[0]],
        &[],
        None,
    );
    assert!(output.status.success(), "{}", stderr_text(&output));
    assert_eq!(output.stdout, text.as_bytes());

    let output = env.run(
        &[
            "fs-read",
            "/home/cua/text.txt",
            "--space",
            &space[0],
            "--json",
        ],
        &[],
        None,
    );
    assert!(output.status.success(), "{}", stderr_text(&output));
    assert_eq!(
        parse_stdout_json(&output),
        json!({"content": text, "encoding": "utf8", "size": text.len()})
    );
    let stdout = String::from_utf8(output.stdout).expect("stdout");
    assert_eq!(stdout.lines().count(), 1, "{stdout}");
}
