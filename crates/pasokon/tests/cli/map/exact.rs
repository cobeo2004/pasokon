use serde_json::json;

use super::super::harness;
use super::super::prepared::{request_json, request_line};
use super::super::proxy::RecordingProxy;
use super::super::support::{Env, stderr_text};
use super::cases::cases;

const SPACE: &str = "0123456789abcdef";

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
            stderr_text(&output)
        );
        let request = proxy.requests().pop().expect("request");
        assert_eq!(
            request_line(&request),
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
            stderr_text(&output)
        );
    }
    let count = pasokon::catalog::table().len();
    assert_eq!(all.len(), count, "dispatch tools");
    assert_eq!(proxy.count(), count);
}
