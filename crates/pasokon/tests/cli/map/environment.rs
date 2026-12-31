use std::net::TcpListener;

use serde_json::json;

use super::super::harness;
use super::super::prepared::request_json;
use super::super::proxy::RecordingProxy;
use super::super::support::{Env, parse_stdout_json, stderr_text};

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
    assert!(output.status.success(), "{}", stderr_text(&output));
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

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn proxy_variables_in_the_real_binary_change_nothing() {
    let proxy = TcpListener::bind(("127.0.0.1", 0)).expect("proxy socket");
    proxy.set_nonblocking(true).expect("proxy nonblocking");
    let proxy_port = proxy.local_addr().expect("proxy addr").port();
    let proxy_url = format!("http://127.0.0.1:{proxy_port}");
    let harness = harness::start().await;
    let env = Env::new();
    env.write_harness(&harness);
    let output = env.run(
        &["space-list", "--json"],
        &[
            ("HTTP_PROXY", &proxy_url),
            ("ALL_PROXY", &proxy_url),
            ("http_proxy", &proxy_url),
            ("all_proxy", &proxy_url),
        ],
        None,
    );
    assert!(output.status.success(), "{}", stderr_text(&output));
    assert_eq!(parse_stdout_json(&output), json!({"spaces": []}));
    assert!(
        proxy.accept().is_err(),
        "the CLI must not connect to the proxy"
    );
}
