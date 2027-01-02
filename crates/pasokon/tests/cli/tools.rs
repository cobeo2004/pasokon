use std::process::{Command, Stdio};

use serde_json::{Value, json};

use super::support::{Env, parse_stdout_json, stderr_text, stdout_text};

fn json_of(answer: pasokon::catalog::Answer) -> Value {
    serde_json::to_value(answer).expect("answer JSON")
}

#[test]
fn tools_work_without_a_daemon_json_or_network() {
    let env = Env::new();
    assert!(!env.data.join("daemon.json").exists());
    let output = env.run(&["tools", "list", "--json"], &[], None);
    assert!(output.status.success(), "{}", stderr_text(&output));
    assert!(output.stderr.is_empty());
    assert_eq!(stdout_text(&output).matches('\n').count(), 1);
    assert_eq!(
        parse_stdout_json(&output),
        json_of(pasokon::catalog::list())
    );

    let output = env.run(&["tools", "list"], &[], None);
    assert!(output.status.success(), "{}", stderr_text(&output));
    assert_eq!(
        stdout_text(&output),
        concat!(
            "control   space_list, space_info, request_human_takeover, takeover_status\n",
            "look   get_screen_size, screenshot, get_desktop_state, get_accessibility_tree\n",
            "apps   list_windows, list_apps, launch_app, focus_window, set_window_frame\n",
            "input   click, move_mouse, drag, scroll, type_text, press_key\n",
            "command   exec\n",
            "browser   browser_open, browser_state, browser_click, browser_type, browser_eval\n",
            "files   fs_read, fs_write, fs_copy_in, fs_copy_out, fs_list\n",
            "project   project_sync, project_setup, project_start, project_status, project_stop\n"
        )
    );
}

#[test]
fn tools_search_json_and_text_show_signatures_examples_and_schema() {
    let env = Env::new();
    let output = env.run(&["tools", "search", "click", "--json"], &[], None);
    assert!(output.status.success(), "{}", stderr_text(&output));
    assert_eq!(
        parse_stdout_json(&output),
        json_of(pasokon::catalog::search("click", None, false).expect("search"))
    );

    let output = env.run(&["tools", "search", "screenshot"], &[], None);
    assert!(output.status.success(), "{}", stderr_text(&output));
    assert_eq!(
        stdout_text(&output),
        concat!(
            "screenshot (look): Take a picture of the desktop screen as a JPEG image\n",
            "  pasokon.screenshot(): Promise<{ image: string; mimeType: 'image/jpeg'; width: number; height: number }>\n",
            "  await pasokon.screenshot()\n"
        )
    );

    let output = env.run(
        &[
            "tools",
            "search",
            "click",
            "--category",
            "browser",
            "--schema",
            "--json",
        ],
        &[],
        None,
    );
    assert!(output.status.success(), "{}", stderr_text(&output));
    let expected =
        json_of(pasokon::catalog::search("click", Some("browser"), true).expect("search"));
    assert_eq!(parse_stdout_json(&output), expected);
    assert!(expected["tools"][0]["schema"].is_object());

    let output = env.run(&["tools", "search", "screenshot", "--schema"], &[], None);
    assert!(output.status.success(), "{}", stderr_text(&output));
    let text = stdout_text(&output);
    assert!(
        text.contains("\n  {\n    \"additionalProperties\": false,"),
        "{text}"
    );
}

#[test]
fn tools_nothing_found_and_errors_use_the_usual_shapes() {
    let env = Env::new();
    let output = env.run(&["tools", "search", "zzz"], &[], None);
    assert!(output.status.success(), "{}", stderr_text(&output));
    let text = stdout_text(&output);
    assert!(
        text.starts_with("No tool matches. These exist:\n"),
        "{text}"
    );
    assert!(text.contains("control   space_list, space_info"), "{text}");

    let output = env.run(&["tools", "search", "zzz", "--json"], &[], None);
    assert!(output.status.success(), "{}", stderr_text(&output));
    let value = parse_stdout_json(&output);
    assert_eq!(value["tools"], json!([]));
    assert!(value["categories"].is_array());

    let output = env.run(&["tools", "describe", "nope"], &[], None);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(
        stderr_text(&output),
        "pasokon: There is no such tool. (invalid_input)\n"
    );

    let output = env.run(&["tools", "describe", "nope", "--json"], &[], None);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
    assert_eq!(
        parse_stdout_json(&output),
        json!({"error": {"code": "invalid_input", "message": "There is no such tool."}})
    );

    let output = env.run(
        &["tools", "search", "click", "--category", "nope"],
        &[],
        None,
    );
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        stderr_text(&output),
        "pasokon: There is no such category. (invalid_input)\n"
    );
}

#[test]
fn tools_describe_accepts_three_spellings_and_shows_schema() {
    let env = Env::new();
    let expected = json_of(pasokon::catalog::describe("browser_open").expect("describe"));
    for name in ["browser_open", "browser-open", "browserOpen"] {
        let output = env.run(&["tools", "describe", name, "--json"], &[], None);
        assert!(output.status.success(), "{name}: {}", stderr_text(&output));
        assert_eq!(parse_stdout_json(&output), expected, "{name}");
    }
    let output = env.run(&["tools", "describe", "browserOpen"], &[], None);
    assert!(output.status.success(), "{}", stderr_text(&output));
    let text = stdout_text(&output);
    assert!(text.contains("browser_open (browser): "), "{text}");
    assert!(text.contains("  pasokon.browserOpen("), "{text}");
    assert!(text.contains("  await pasokon.browserOpen("), "{text}");
    assert!(
        text.contains("\n  {\n    \"additionalProperties\": false,"),
        "{text}"
    );
}

#[test]
fn tools_with_a_closed_stdout_exit_one() {
    let env = Env::new();
    let mut child = Command::new(env!("CARGO_BIN_EXE_pasokon"))
        .env_clear()
        .env("HOME", &env.home)
        .current_dir(&env.cwd)
        .args(["tools", "list"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn pasokon");
    drop(child.stdout.take());
    let output = child.wait_with_output().expect("wait pasokon");
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty(), "{}", stderr_text(&output));
}
