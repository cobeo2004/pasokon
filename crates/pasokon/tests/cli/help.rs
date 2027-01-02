use super::support::{Env, stderr_text, stdout_text};

#[test]
fn version_stays_the_same() {
    let env = Env::new();
    let output = env.run(&["--version"], &[], None);
    assert!(output.status.success(), "status: {:?}", output.status);
    assert_eq!(stdout_text(&output), "pasokon 0.1.0\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn help_goes_to_stdout_with_zero_and_no_command_goes_to_stderr_with_two() {
    let env = Env::new();
    for args in [vec!["--help"], vec!["help"], vec!["help", "click"]] {
        let output = env.run(&args, &[], None);
        assert_eq!(output.status.code(), Some(0), "args: {args:?}");
        let stdout = stdout_text(&output);
        assert!(stdout.contains("Usage:"), "args: {args:?}: {stdout}");
        assert!(output.stderr.is_empty(), "args: {args:?}");
    }
    let output = env.run(&[], &[], None);
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let stderr = stderr_text(&output);
    assert!(stderr.contains("Usage:"), "{stderr}");
    assert!(stderr.contains("pasokon"), "{stderr}");
    for args in [
        vec!["--version", "extra"],
        vec!["click", "not-a-number"],
        vec!["--json", "click", "not-a-number"],
        vec!["screenshot"],
    ] {
        let output = env.run(&args, &[], None);
        assert_eq!(output.status.code(), Some(2), "args: {args:?}");
        assert!(output.stdout.is_empty(), "args: {args:?}");
        let stderr = stderr_text(&output);
        assert!(stderr.contains("error:"), "args: {args:?}: {stderr}");
    }
}

#[test]
fn command_help_is_one_sentence_and_names_secret_safe_stdin() {
    let env = Env::new();
    let output = env.run(&["--help"], &[], None);
    let root = stdout_text(&output);
    for name in [
        "doctor",
        "space-list",
        "space-info",
        "request-human-takeover",
        "takeover-status",
        "get-screen-size",
        "screenshot",
        "get-desktop-state",
        "list-windows",
        "list-apps",
        "get-accessibility-tree",
        "focus-window",
        "set-window-frame",
        "launch-app",
        "click",
        "move-mouse",
        "drag",
        "scroll",
        "type-text",
        "press-key",
        "exec",
        "browser-open",
        "browser-state",
        "browser-click",
        "browser-type",
        "browser-eval",
        "fs-read",
        "fs-list",
        "fs-write",
        "fs-copy-in",
        "fs-copy-out",
        "project",
    ] {
        assert!(root.contains(name), "missing command {name}");
    }
    for name in [
        "type-text",
        "exec",
        "fs-write",
        "request-human-takeover",
        "browser-type",
        "browser-eval",
    ] {
        let output = env.run(&[name, "--help"], &[], None);
        assert_eq!(output.status.code(), Some(0), "{name}");
        let stdout = stdout_text(&output);
        assert!(
            stdout.contains(
                "other programs of this user can see arguments, so secrets go through stdin"
            ),
            "{name}: {stdout}"
        );
        assert!(stdout.contains("--space"), "{name}: {stdout}");
        assert!(stdout.contains("--json"), "{name}: {stdout}");
    }
    let open = stdout_text(&env.run(&["browser-open", "--help"], &[], None));
    assert!(
        open.contains("other programs of this user can see arguments"),
        "{open}"
    );
    for name in ["type-text", "press-key"] {
        let output = env.run(&[name, "--help"], &[], None);
        assert_eq!(output.status.code(), Some(0), "{name}");
        let stdout = stdout_text(&output);
        assert!(
            stdout.contains("Put -- before text that looks like an option, such as -h"),
            "{name}: {stdout}"
        );
    }
    let takeover = stdout_text(&env.run(&["request-human-takeover", "--help"], &[], None));
    assert!(takeover.contains("killed"), "{takeover}");
    assert!(takeover.contains("takeover-status"), "{takeover}");
    let doctor = stdout_text(&env.run(&["doctor", "--help"], &[], None));
    assert!(
        doctor.contains("Check what pasokon needs on this Mac."),
        "{doctor}"
    );
}

#[test]
fn dispatch_names_all_have_a_command() {
    let env = Env::new();
    let help = stdout_text(&env.run(&["--help"], &[], None));
    let names: Vec<String> = pasokon::catalog::table()
        .iter()
        .map(|info| info.name.to_string())
        .collect();
    assert!(!names.is_empty(), "no tool names found in the catalog");
    let commands = help
        .lines()
        .skip_while(|line| line.trim() != "Commands:")
        .skip(1)
        .take_while(|line| !line.trim().is_empty())
        .filter_map(|line| line.split_whitespace().next())
        .collect::<Vec<_>>();
    for tool in names {
        let dashed = if tool.starts_with("project_") {
            "project".to_string()
        } else {
            tool.replace('_', "-")
        };
        assert!(
            commands.contains(&dashed.as_str()),
            "dispatch tool {tool} has no command {dashed}"
        );
    }
    let project = stdout_text(&env.run(&["project", "--help"], &[], None));
    for name in ["sync", "setup", "start", "status", "stop"] {
        assert!(project.contains(name), "{project}");
    }
}

#[test]
fn clap_types_do_not_implement_debug() {
    for source in [
        include_str!("../../src/cli/args/command.rs"),
        include_str!("../../src/cli/args/browser.rs"),
        include_str!("../../src/cli/args/control.rs"),
        include_str!("../../src/cli/args/desktop.rs"),
        include_str!("../../src/cli/args/files.rs"),
        include_str!("../../src/cli/args/project.rs"),
        include_str!("../../src/cli/args/tools.rs"),
    ] {
        assert!(!source.contains("Debug"));
    }
}
