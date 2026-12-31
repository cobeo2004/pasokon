use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Stdio};
use std::time::Duration;

use pasokon_core::{Owner, Private};
use serde_json::{Value, json};

use super::harness;
use super::support::{Env, parse_stdout_json, stderr_text, stdout_text};
use super::wait::wait_until;

fn mode(path: &std::path::Path) -> u32 {
    std::fs::metadata(path)
        .expect("metadata")
        .permissions()
        .mode()
        & 0o777
}

async fn take_op(harness: &harness::Harness, id: pasokon_core::SpaceId) {
    let response = harness
        .op("POST", &format!("/v1/operator/spaces/{id}/take"), "{}")
        .await;
    assert_eq!(response.status, 200, "{}", response.text());
}

async fn hand_back_op(harness: &harness::Harness, id: pasokon_core::SpaceId, note: &str) {
    let epoch = harness
        .hub
        .snapshot()
        .spaces
        .into_iter()
        .find(|space| space.id == id)
        .expect("space")
        .lease
        .epoch;
    let body = json!({"epoch": epoch, "note": note}).to_string();
    let response = harness
        .op(
            "POST",
            &format!("/v1/operator/spaces/{id}/hand-back"),
            &body,
        )
        .await;
    assert_eq!(response.status, 200, "{}", response.text());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn script_from_file_stdin_and_e_prints_the_report() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let env = Env::new();
    env.write_harness(&harness);
    let space = id.to_string();
    let path = env.temp.path().join("script.js");
    std::fs::write(&path, "return 40 + 2;").expect("script file");

    for args in [
        vec![
            "run",
            path.to_str().expect("path"),
            "--space",
            &space,
            "--json",
        ],
        vec!["run", "-", "--space", &space, "--json"],
        vec!["run", "-e", "return 40 + 2;", "--space", &space, "--json"],
    ] {
        let stdin = if args[1] == "-" {
            Some(b"return 40 + 2;".as_slice())
        } else {
            None
        };
        let output = env.run(&args, &[], stdin);
        assert!(
            output.status.success(),
            "{args:?}: {}",
            stderr_text(&output)
        );
        assert!(output.stderr.is_empty());
        let stdout = stdout_text(&output);
        assert_eq!(stdout.matches('\n').count(), 1);
        assert_eq!(
            parse_stdout_json(&output),
            json!({"ok": true, "result": 42, "logs": [], "callsMade": 0, "images": []}),
            "{args:?}"
        );
    }

    let output = env.run(&["run", "-e", "return 1;", "--space", &space], &[], None);
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    let pretty: Value = serde_json::from_slice(&output.stdout).expect("pretty JSON");
    assert_eq!(pretty["ok"], json!(true));
    assert_eq!(pretty["result"], json!(1));
    assert!(stdout_text(&output).contains('\n'));

    let output = env.run(
        &[
            "run",
            "-e",
            "throw new Error('bad');",
            "--space",
            &space,
            "--json",
        ],
        &[],
        None,
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
    let value = parse_stdout_json(&output);
    assert_eq!(value["ok"], json!(false));
    assert_eq!(value["error"]["code"], json!("script_error"));
    assert_eq!(value["error"]["message"], json!("Error: bad"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn bad_scripts_and_usage_are_checked_before_the_daemon() {
    let env = Env::new();
    let big = env.temp.path().join("big.js");
    std::fs::write(&big, format!("return 1;{}", " ".repeat(64 * 1024))).expect("big file");
    let output = env.run(&["run", big.to_str().expect("path"), "--json"], &[], None);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
    let value = parse_stdout_json(&output);
    assert_eq!(value["error"]["code"], json!("file_too_large"));
    assert_eq!(value["error"]["message"], json!("The input is too large."));

    let bad = env.temp.path().join("bad.js");
    std::fs::write(&bad, [0xff, 0xfe]).expect("bad file");
    let output = env.run(&["run", bad.to_str().expect("path"), "--json"], &[], None);
    assert_eq!(output.status.code(), Some(1));
    let value = parse_stdout_json(&output);
    assert_eq!(value["error"]["code"], json!("invalid_input"));
    assert_eq!(value["error"]["message"], json!("The input is not valid."));

    let big_arg = "a".repeat(64 * 1024 + 1);
    let output = env.run(&["run", "-e", &big_arg, "--json"], &[], None);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        parse_stdout_json(&output)["error"]["code"],
        json!("file_too_large")
    );

    let output = env.run(&["run", "-e", "", "--json"], &[], None);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        parse_stdout_json(&output)["error"]["code"],
        json!("invalid_input")
    );

    for args in [
        vec!["run"],
        vec!["run", "a.js", "-e", "return 1;"],
        vec!["run", "-e", "return 1;", "--timeout", "0"],
        vec!["run", "-e", "return 1;", "--timeout", "301"],
    ] {
        let output = env.run(&args, &[], None);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        assert!(stderr_text(&output).contains("error:"), "{args:?}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn out_dir_saves_pictures_with_0600_and_next_free_names() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let env = Env::new();
    env.write_harness(&harness);
    let space = id.to_string();
    let dir = env.temp.path().join("pics");
    std::fs::create_dir_all(&dir).expect("pics dir");
    let script = "await pasokon.attachImage({ image: '/9j/', mimeType: 'image/jpeg', width: 2, height: 3 }); return 'saved';";
    let output = env.run(
        &[
            "run",
            "-e",
            script,
            "--space",
            &space,
            "--out-dir",
            dir.to_str().expect("dir"),
            "--json",
        ],
        &[],
        None,
    );
    assert!(output.status.success(), "{}", stderr_text(&output));
    assert!(output.stderr.is_empty());
    let value = parse_stdout_json(&output);
    let path = dir.join("pasokon-1.jpg");
    assert_eq!(
        value["images"],
        json!([{"width": 2, "height": 3, "mimeType": "image/jpeg", "path": path.to_string_lossy()}]),
        "{value}"
    );
    assert_eq!(std::fs::read(&path).expect("picture"), [0xff, 0xd8, 0xff]);
    assert_eq!(mode(&path), 0o600);
    let leftovers: Vec<String> = std::fs::read_dir(&dir)
        .expect("read dir")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(".pasokon-"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");

    let first = dir.join("pasokon-1.jpg");
    std::fs::write(&first, b"old picture").expect("old picture");
    let output = env.run(
        &[
            "run",
            "-e",
            script,
            "--space",
            &space,
            "--out-dir",
            dir.to_str().expect("dir"),
            "--json",
        ],
        &[],
        None,
    );
    assert!(output.status.success(), "{}", stderr_text(&output));
    let value = parse_stdout_json(&output);
    let second = dir.join("pasokon-2.jpg");
    assert_eq!(value["images"][0]["path"], json!(second.to_string_lossy()));
    assert_eq!(std::fs::read(&first).expect("old"), b"old picture");
    assert_eq!(std::fs::read(&second).expect("new"), [0xff, 0xd8, 0xff]);

    let output = env.run(
        &["run", "-e", script, "--space", &space, "--json"],
        &[],
        None,
    );
    assert!(output.status.success());
    let value = parse_stdout_json(&output);
    assert!(value["images"][0].get("path").is_none(), "{value}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn out_dir_is_checked_and_write_failure_still_prints_the_report() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let env = Env::new();
    env.write_harness(&harness);
    let space = id.to_string();
    let missing = env.temp.path().join("missing");
    let output = env.run(
        &[
            "run",
            "-e",
            "return 1;",
            "--space",
            &space,
            "--out-dir",
            missing.to_str().expect("path"),
            "--json",
        ],
        &[],
        None,
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
    assert_eq!(
        parse_stdout_json(&output)["error"]["code"],
        json!("invalid_input")
    );

    let file = env.temp.path().join("plain-file");
    std::fs::write(&file, b"x").expect("file");
    let output = env.run(
        &[
            "run",
            "-e",
            "return 1;",
            "--space",
            &space,
            "--out-dir",
            file.to_str().expect("path"),
            "--json",
        ],
        &[],
        None,
    );
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        parse_stdout_json(&output)["error"]["code"],
        json!("invalid_input")
    );

    let locked = env.temp.path().join("locked");
    std::fs::create_dir_all(&locked).expect("locked dir");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o500)).expect("lock dir");
    let script = "await pasokon.attachImage({ image: '/9j/', mimeType: 'image/jpeg', width: 1, height: 1 }); return 'kept';";
    let output = env.run(
        &[
            "run",
            "-e",
            script,
            "--space",
            &space,
            "--out-dir",
            locked.to_str().expect("path"),
            "--json",
        ],
        &[],
        None,
    );
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700)).expect("unlock dir");
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(parse_stdout_json(&output)["ok"], json!(true));
    assert_eq!(parse_stdout_json(&output)["result"], json!("kept"));
    let stderr = stderr_text(&output);
    assert_eq!(stderr.lines().count(), 1, "{stderr}");
    assert!(stderr.starts_with("pasokon:"), "{stderr}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sigint_and_sigterm_cancel_and_exit_130_or_143() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let env = Env::new();
    env.write_harness(&harness);
    let space = id.to_string();
    let reset = "import os, signal, sys; signal.signal(signal.SIGINT, signal.SIG_DFL); signal.signal(signal.SIGTERM, signal.SIG_DFL); os.execv(sys.argv[1], sys.argv[1:])";
    for (signal_name, expected) in [("INT", 130), ("TERM", 143)] {
        let script = "await pasokon.moveMouse({ x: 9, y: 9 });\nwhile (true) {}".to_string();
        let child = Command::new("/usr/bin/python3")
            .env_clear()
            .env("HOME", &env.home)
            .current_dir(&env.cwd)
            .arg("-I")
            .arg("-c")
            .arg(reset)
            .arg(env!("CARGO_BIN_EXE_pasokon"))
            .args([
                "--space",
                &space,
                "run",
                "-e",
                &script,
                "--timeout",
                "60",
                "--json",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn pasokon");
        let child_pid = child.id();
        let before = harness.observed_pointer().len();
        wait_until(
            || async { (harness.observed_pointer().len() > before).then_some(()) },
            Duration::from_secs(5),
        )
        .await;
        let status = Command::new("kill")
            .arg(format!("-{signal_name}"))
            .arg(child_pid.to_string())
            .status()
            .expect("run kill");
        assert!(status.success(), "kill -{signal_name} failed");
        let handle = tokio::task::spawn_blocking(move || child.wait_with_output().expect("wait"));
        let output = tokio::time::timeout(Duration::from_secs(10), handle)
            .await
            .expect("pasokon did not exit after signal")
            .expect("join");
        assert_eq!(
            output.status.code(),
            Some(expected),
            "stderr: {}",
            stderr_text(&output)
        );
        assert!(output.stderr.is_empty(), "{}", stderr_text(&output));
        let value: Value = serde_json::from_slice(&output.stdout).expect("report JSON");
        assert_eq!(value["ok"], json!(false));
        assert_eq!(value["error"]["code"], json!("cancelled"));
        assert_eq!(
            value["error"]["message"],
            json!("The script was cancelled.")
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn waiting_for_a_person_prints_to_stderr_from_the_cli() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let env = Env::new();
    env.write_harness(&harness);
    let space = id.to_string();
    let child = env.spawn(
        &[
            "--space",
            &space,
            "run",
            "-e",
            "return await pasokon.requestHumanTakeover({ reason: 'help', timeoutSeconds: 30 });",
            "--json",
        ],
        &[],
    );
    wait_until(
        || async {
            harness
                .hub
                .snapshot()
                .spaces
                .into_iter()
                .find(|view| view.id == id)
                .filter(|view| view.lease.owner == Owner::AgentRequestedHuman)
                .map(|_| ())
        },
        Duration::from_secs(5),
    )
    .await;
    take_op(&harness, id).await;
    hand_back_op(&harness, id, "done").await;
    let handle = tokio::task::spawn_blocking(move || child.wait_with_output().expect("wait"));
    let output = tokio::time::timeout(Duration::from_secs(10), handle)
        .await
        .expect("pasokon did not finish")
        .expect("join");
    assert!(output.status.success(), "{}", stderr_text(&output));
    assert_eq!(stderr_text(&output), "Waiting for a person.\n");
    let value = parse_stdout_json(&output);
    assert_eq!(
        value["result"],
        json!({"handedBack": true, "humanNote": "done"})
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn closed_stdout_exits_one_and_stderr_stays_clean() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let env = Env::new();
    env.write_harness(&harness);
    let space = id.to_string();
    let mut child = Command::new(env!("CARGO_BIN_EXE_pasokon"))
        .env_clear()
        .env("HOME", &env.home)
        .current_dir(&env.cwd)
        .args([
            "--space",
            &space,
            "run",
            "-e",
            "return 'secret-result';",
            "--json",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn pasokon");
    drop(child.stdout.take());
    let output = child.wait_with_output().expect("wait pasokon");
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty(), "{}", stderr_text(&output));

    let output = env.run(
        &[
            "run",
            "-e",
            "console.log('SECRET_LOG');\nawait pasokon.fsRead({ path: '/SECRET_ARG' }).catch(() => {});\nreturn 'SECRET_RESULT';",
            "--space",
            &space,
            "--json",
        ],
        &[],
        None,
    );
    assert!(output.status.success());
    let stdout = stdout_text(&output);
    assert!(stdout.contains("SECRET_LOG") && stdout.contains("SECRET_RESULT"));
    let stderr = stderr_text(&output);
    for secret in [
        "SECRET_LOG",
        "SECRET_RESULT",
        "SECRET_ARG",
        "secret-token",
        "Bearer",
    ] {
        assert!(!stderr.contains(secret), "{secret} on stderr: {stderr}");
    }
    assert!(!stderr.contains(harness.server.agent_token()), "{stderr}");
    assert!(!stderr.contains(&harness.port().to_string()), "{stderr}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn run_prints_the_waiting_note_stderr_line_once_after_the_report() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let taken = harness.hub.take(id).await.expect("take");
    harness
        .hub
        .hand_back(id, taken.epoch, Some(Private::new("SECRET-NOTE-TEXT")))
        .expect("hand back");
    let env = Env::new();
    env.write_harness(&harness);
    let space = id.to_string();
    let note_line = "pasokon: a person handed control back with a note. Run \"pasokon takeover-status\" to read it.\n";

    for (script, ok, code) in [
        ("return 'ok';", true, 0),
        ("throw new Error('bad');", false, 1),
    ] {
        let output = env.run(
            &["--space", &space, "run", "-e", script, "--json"],
            &[],
            None,
        );
        assert_eq!(output.status.code(), Some(code), "{}", stderr_text(&output));
        let value = parse_stdout_json(&output);
        assert_eq!(value["ok"], json!(ok), "{value}");
        assert_eq!(value["noteWaiting"], json!(true), "{value}");
        let stdout = stdout_text(&output);
        assert!(!stdout.contains("SECRET-NOTE-TEXT"), "{stdout}");
        assert_eq!(stderr_text(&output), note_line);
        assert_eq!(stderr_text(&output).matches(note_line).count(), 1);
    }
}
