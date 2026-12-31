use serde_json::{Value, json};

use super::harness;
use super::prepared::request_json;
use super::proxy::RecordingProxy;
use super::support::Env;

const SPACE: &str = "0123456789abcdef";

struct Case {
    command: &'static str,
    tool: &'static str,
    args: &'static [&'static str],
    expected: Value,
}

fn cases(cwd: &str) -> Vec<Case> {
    vec![
        Case {
            command: "space-list",
            tool: "space_list",
            args: &[],
            expected: json!({}),
        },
        Case {
            command: "space-info",
            tool: "space_info",
            args: &[],
            expected: json!({}),
        },
        Case {
            command: "get-screen-size",
            tool: "get_screen_size",
            args: &[],
            expected: json!({}),
        },
        Case {
            command: "get-desktop-state",
            tool: "get_desktop_state",
            args: &[],
            expected: json!({}),
        },
        Case {
            command: "list-windows",
            tool: "list_windows",
            args: &[],
            expected: json!({}),
        },
        Case {
            command: "list-apps",
            tool: "list_apps",
            args: &[],
            expected: json!({}),
        },
        Case {
            command: "get-accessibility-tree",
            tool: "get_accessibility_tree",
            args: &["1:42"],
            expected: json!({"windowId": "1:42"}),
        },
        Case {
            command: "focus-window",
            tool: "focus_window",
            args: &["2:7"],
            expected: json!({"windowId": "2:7"}),
        },
        Case {
            command: "set-window-frame",
            tool: "set_window_frame",
            args: &["3:9", "-1.5", "-2.5", "100.25", "50.75"],
            expected: json!({
                "windowId": "3:9",
                "x": -1.5,
                "y": -2.5,
                "width": 100.25,
                "height": 50.75
            }),
        },
        Case {
            command: "launch-app",
            tool: "launch_app",
            args: &["firefox", "--", "--new-window", "-P"],
            expected: json!({"name": "firefox", "args": ["--new-window", "-P"]}),
        },
        Case {
            command: "screenshot",
            tool: "screenshot",
            args: &[],
            expected: json!({}),
        },
        Case {
            command: "click",
            tool: "click",
            args: &[
                "-10",
                "-20",
                "--button",
                "right",
                "--count",
                "3",
                "--modifier",
                "ctrl",
                "--modifier",
                "shift",
            ],
            expected: json!({
                "x": -10.0,
                "y": -20.0,
                "button": "right",
                "count": 3,
                "modifiers": ["ctrl", "shift"]
            }),
        },
        Case {
            command: "move-mouse",
            tool: "move_mouse",
            args: &["-1.25", "2.5"],
            expected: json!({"x": -1.25, "y": 2.5}),
        },
        Case {
            command: "drag",
            tool: "drag",
            args: &["-1", "-2", "3", "4", "--button", "middle"],
            expected: json!({
                "fromX": -1.0,
                "fromY": -2.0,
                "toX": 3.0,
                "toY": 4.0,
                "button": "middle"
            }),
        },
        Case {
            command: "scroll",
            tool: "scroll",
            args: &["5", "6", "--dx", "-7"],
            expected: json!({"x": 5.0, "y": 6.0, "dx": -7.0, "dy": 0.0}),
        },
        Case {
            command: "type-text",
            tool: "type_text",
            args: &["héllo 🌍\n"],
            expected: json!({"text": "héllo 🌍\n"}),
        },
        Case {
            command: "press-key",
            tool: "press_key",
            args: &[
                "Return",
                "--modifier",
                "ctrl",
                "--modifier",
                "shift",
                "--repeat",
                "2",
            ],
            expected: json!({
                "key": "Return",
                "modifiers": ["ctrl", "shift"],
                "repeat": 2
            }),
        },
        Case {
            command: "exec",
            tool: "exec",
            args: &[
                "--cwd",
                "/home/cua",
                "--timeout-seconds",
                "30",
                "echo -n héllo",
            ],
            expected: json!({
                "command": "echo -n héllo",
                "cwd": "/home/cua",
                "timeoutSeconds": 30
            }),
        },
        Case {
            command: "fs-read",
            tool: "fs_read",
            args: &["/home/cua/a.txt"],
            expected: json!({"path": "/home/cua/a.txt"}),
        },
        Case {
            command: "fs-list",
            tool: "fs_list",
            args: &["/home/cua"],
            expected: json!({"path": "/home/cua"}),
        },
        Case {
            command: "fs-write",
            tool: "fs_write",
            args: &["/home/cua/b.txt", "--content", "hello"],
            expected: json!({"path": "/home/cua/b.txt", "content": "hello"}),
        },
        Case {
            command: "fs-copy-in",
            tool: "fs_copy_in",
            args: &["rel.txt", "/home/cua/rel.txt"],
            expected: json!({
                "from": format!("{cwd}/rel.txt"),
                "to": "/home/cua/rel.txt"
            }),
        },
        Case {
            command: "fs-copy-out",
            tool: "fs_copy_out",
            args: &["/home/cua/out.txt", "out.txt"],
            expected: json!({
                "from": "/home/cua/out.txt",
                "to": format!("{cwd}/out.txt")
            }),
        },
        Case {
            command: "request-human-takeover",
            tool: "request_human_takeover",
            args: &["please sign in", "--timeout-seconds", "30"],
            expected: json!({"reason": "please sign in", "timeoutSeconds": 30}),
        },
        Case {
            command: "takeover-status",
            tool: "takeover_status",
            args: &["--wait-seconds", "5"],
            expected: json!({"waitSeconds": 5}),
        },
    ]
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_command_sends_the_exact_tool_name_and_json() {
    let harness = harness::start().await;
    let proxy = RecordingProxy::start(harness.port()).await;
    let env = Env::new();
    env.write_info(proxy.port, std::process::id(), harness.server.agent_token());
    let cwd = env.cwd_string();
    let all = cases(&cwd);
    for (index, case) in all.iter().enumerate() {
        let mut args: Vec<&str> = Vec::new();
        if index % 2 == 0 {
            args.extend(["--space", SPACE, "--json", case.command]);
            args.extend(case.args.iter().copied());
        } else {
            args.push(case.command);
            args.extend(["--space", SPACE, "--json"]);
            args.extend(case.args.iter().copied());
        }
        let output = env.run(&args, &[], None);
        let count = proxy.count();
        assert_eq!(
            count,
            index + 1,
            "command {} did not send one request: {}",
            case.command,
            super::support::stderr_text(&output)
        );
        let request = proxy.requests().pop().expect("request");
        assert_eq!(
            super::prepared::request_line(&request),
            format!("POST /v1/agent/tools/{} HTTP/1.1", case.tool)
        );
        let expected = json!({
            "space": {"id": SPACE, "cwd": cwd},
            "agent": {"id": "cli", "label": "Agent"},
            "args": case.expected
        });
        let actual = request_json(&request);
        assert_eq!(
            actual,
            expected,
            "command {} sent the wrong JSON: {}",
            case.command,
            super::support::stderr_text(&output)
        );
    }
    assert_eq!(all.len(), 25, "dispatch tools in main");
    assert_eq!(proxy.count(), 25);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn environment_agent_and_space_parts_reach_the_daemon() {
    let harness = harness::start().await;
    let proxy = RecordingProxy::start(harness.port()).await;
    let env = Env::new();
    env.write_info(proxy.port, std::process::id(), harness.server.agent_token());
    let output = env.run(
        &["space-list", "--json"],
        &[
            ("PASOKON_AGENT_ID", "env.id-1"),
            ("PASOKON_AGENT_LABEL", "Env Bot"),
            ("PASOKON_SPACE_ID", "fedcba9876543210"),
        ],
        None,
    );
    assert!(
        output.status.success(),
        "{}",
        super::support::stderr_text(&output)
    );
    let request = proxy.requests().pop().expect("request");
    assert_eq!(
        request_json(&request),
        json!({
            "space": {
                "env": "fedcba9876543210",
                "cwd": env.cwd_string()
            },
            "agent": {"id": "env.id-1", "label": "Env Bot"},
            "args": {}
        })
    );
}
