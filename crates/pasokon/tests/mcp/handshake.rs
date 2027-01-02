use std::time::Duration;

use pasokon::catalog;
use serde_json::{Value, json};

use super::support::{Env, code, direct};

const CODE_INSTRUCTIONS: &str = "An isolated desktop computer for this workspace. Use search to find functions, then execute to run JavaScript that calls them.";
const DIRECT_INSTRUCTIONS: &str = "An isolated desktop computer for this workspace.";

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn code_mode_handshake_lists_search_and_execute_within_the_budget() {
    let env = Env::new();
    assert!(!env.data.join("daemon.json").exists());
    let mut wire = super::support::with_args(&env, &["mcp"], &[]).await;
    let mut probe = super::support::Wire::start(&env, &["mcp"], &[]).await;
    let init = probe.handshake().await;
    assert_eq!(init["serverInfo"]["name"], json!("pasokon"));
    assert_eq!(
        init["serverInfo"]["version"],
        json!(env!("CARGO_PKG_VERSION"))
    );
    assert_eq!(init["instructions"], json!(CODE_INSTRUCTIONS));
    let capabilities = init["capabilities"].as_object().expect("capabilities");
    assert_eq!(capabilities.len(), 1, "{capabilities:?}");
    assert!(capabilities.contains_key("tools"), "{capabilities:?}");

    let response = probe.request("tools/list", json!({})).await;
    assert!(response.get("error").is_none(), "{response}");
    let tools = response["result"]["tools"].as_array().expect("tools");
    let names: Vec<&str> = tools
        .iter()
        .map(|tool| tool["name"].as_str().expect("name"))
        .collect();
    assert_eq!(names, vec!["search", "execute"]);
    for tool in tools {
        assert_eq!(tool["inputSchema"]["type"], json!("object"));
        assert!(tool.get("outputSchema").is_none(), "{tool}");
        assert!(tool.get("title").is_some(), "{tool}");
        assert!(tool.get("description").is_some(), "{tool}");
    }
    assert_eq!(tools[0]["title"], json!("Search computer functions"));
    assert_eq!(tools[0]["annotations"]["readOnlyHint"], json!(true));
    assert_eq!(tools[0]["annotations"]["openWorldHint"], json!(false));
    assert_eq!(
        tools[0]["inputSchema"]["properties"]["category"]["description"],
        json!("One of: control, look, apps, input, command, browser, files, project")
    );
    assert_eq!(tools[1]["title"], json!("Run a script on the computer"));
    assert_eq!(tools[1]["annotations"]["destructiveHint"], json!(true));
    assert_eq!(tools[1]["annotations"]["openWorldHint"], json!(true));
    assert_eq!(
        tools[1]["inputSchema"]["properties"]["timeoutSeconds"]["type"],
        json!("integer")
    );
    assert_eq!(tools[1]["inputSchema"]["required"], json!(["script"]));

    let list_bytes = serde_json::to_string(&response).expect("list JSON").len();
    let instruction_bytes = serde_json::to_string(&init["instructions"])
        .expect("instructions JSON")
        .len();
    let total = list_bytes + instruction_bytes;
    println!("tools/list plus instructions: {total} bytes");
    assert!(
        total <= 4500,
        "tools/list plus instructions is {total} bytes"
    );

    wire.close_stdin().await;
    let status = wire.wait_exit(Duration::from_secs(3)).await.expect("exit");
    assert_eq!(status.code(), Some(0));
    probe.close_stdin().await;
    let status = probe.wait_exit(Duration::from_secs(3)).await.expect("exit");
    assert_eq!(status.code(), Some(0));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn direct_mode_lists_the_catalog_in_order_with_object_schemas() {
    let env = Env::new();
    assert!(!env.data.join("daemon.json").exists());
    let mut wire = super::support::with_args(&env, &["mcp", "--mode", "direct"], &[]).await;
    let init = wire.handshake().await;
    assert_eq!(init["instructions"], json!(DIRECT_INSTRUCTIONS));
    let response = wire.request("tools/list", json!({})).await;
    let tools = response["result"]["tools"].as_array().expect("tools");
    let table = catalog::table();
    let expected: Vec<&str> = table.iter().map(|info| info.name).collect();
    let names: Vec<&str> = tools
        .iter()
        .map(|tool| tool["name"].as_str().expect("name"))
        .collect();
    assert_eq!(names, expected);
    for (tool, info) in tools.iter().zip(table.iter()) {
        let described = match catalog::describe(info.name) {
            Ok(catalog::Answer::Tool(answer)) => answer,
            _ => panic!("describe {}", info.name),
        };
        assert_eq!(tool["description"], json!(described.description));
        assert_eq!(
            tool["inputSchema"]["type"],
            json!("object"),
            "{}",
            info.name
        );
        let read_only = described.category == "look"
            || matches!(
                info.name,
                "space_list"
                    | "space_info"
                    | "takeover_status"
                    | "fs_read"
                    | "fs_list"
                    | "list_windows"
                    | "list_apps"
                    | "browser_state"
            );
        if read_only {
            assert_eq!(
                tool["annotations"]["readOnlyHint"],
                json!(true),
                "{}",
                info.name
            );
        } else {
            assert!(tool.get("annotations").is_none(), "{}", info.name);
        }
    }
    wire.close_stdin().await;
    let status = wire.wait_exit(Duration::from_secs(3)).await.expect("exit");
    assert_eq!(status.code(), Some(0));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_daemon_is_needed_for_tools_and_search_and_calls_answer_daemon_not_running() {
    let env = Env::new();
    let mut code_wire = code(&env, None).await;
    let listed = code_wire.call_tool("search", json!({})).await;
    assert_eq!(listed["result"]["isError"], json!(false));
    let text = listed["result"]["content"][0]["text"]
        .as_str()
        .expect("text");
    assert!(text.contains("control: spaceList"), "{text}");
    let executed = code_wire
        .call_tool("execute", json!({"script": "return 1;"}))
        .await;
    assert_eq!(executed["result"]["isError"], json!(true));
    let report: Value = serde_json::from_str(
        executed["result"]["content"][0]["text"]
            .as_str()
            .expect("report text"),
    )
    .expect("report JSON");
    assert_eq!(report["ok"], json!(false));
    assert_eq!(report["error"]["code"], json!("daemon_not_running"));
    assert_eq!(
        report["error"]["message"],
        json!("The pasokon service is not running. Open Orca with the pasokon plugin on.")
    );
    code_wire.close_stdin().await;
    let status = code_wire
        .wait_exit(Duration::from_secs(3))
        .await
        .expect("exit");
    assert_eq!(status.code(), Some(0));

    let mut direct_wire = direct(&env, None).await;
    let answer = direct_wire.call_tool("space_list", json!({})).await;
    assert_eq!(answer["result"]["isError"], json!(true));
    let body: Value = serde_json::from_str(
        answer["result"]["content"][0]["text"]
            .as_str()
            .expect("error text"),
    )
    .expect("error JSON");
    assert_eq!(body["error"]["code"], json!("daemon_not_running"));
    direct_wire.close_stdin().await;
    let status = direct_wire
        .wait_exit(Duration::from_secs(3))
        .await
        .expect("exit");
    assert_eq!(status.code(), Some(0));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_handshake_exits_one() {
    let env = Env::new();
    let mut wire = super::support::Wire::start(&env, &["mcp"], &[]).await;
    wire.close_stdin().await;
    let status = wire.wait_exit(Duration::from_secs(10)).await.expect("exit");
    assert_eq!(status.code(), Some(1));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_a_mode_file_or_daemon_mcp_shows_two_tools() {
    let env = Env::new();
    assert!(!env.data.join("daemon.json").exists());
    assert!(!env.data.join("mcp.json").exists());
    let mut wire = super::support::with_args(&env, &["mcp"], &[]).await;
    let init = wire.handshake().await;
    assert_eq!(init["instructions"], json!(CODE_INSTRUCTIONS));
    let response = wire.request("tools/list", json!({})).await;
    let tools = response["result"]["tools"].as_array().expect("tools");
    let names: Vec<&str> = tools
        .iter()
        .map(|tool| tool["name"].as_str().expect("name"))
        .collect();
    assert_eq!(names, vec!["search", "execute"]);
    wire.close_stdin().await;
    let status = wire.wait_exit(Duration::from_secs(3)).await.expect("exit");
    assert_eq!(status.code(), Some(0));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_direct_mcp_file_shows_every_tool_without_a_mode_argument() {
    let env = Env::new();
    assert!(!env.data.join("daemon.json").exists());
    super::daemon_file::write_mode(&env.data.join("mcp.json"), br#"{"mode":"direct"}"#, 0o600);
    let mut wire = super::support::with_args(&env, &["mcp"], &[]).await;
    let init = wire.handshake().await;
    assert_eq!(init["instructions"], json!(DIRECT_INSTRUCTIONS));
    let response = wire.request("tools/list", json!({})).await;
    let tools = response["result"]["tools"].as_array().expect("tools");
    let table = catalog::table();
    let expected: Vec<&str> = table.iter().map(|info| info.name).collect();
    let names: Vec<&str> = tools
        .iter()
        .map(|tool| tool["name"].as_str().expect("name"))
        .collect();
    assert_eq!(names, expected);
    wire.close_stdin().await;
    let status = wire.wait_exit(Duration::from_secs(3)).await.expect("exit");
    assert_eq!(status.code(), Some(0));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_mode_argument_wins_over_the_file() {
    let direct = Env::new();
    super::daemon_file::write_mode(
        &direct.data.join("mcp.json"),
        br#"{"mode":"direct"}"#,
        0o600,
    );
    let mut code_wire =
        super::support::with_args(&direct, &["mcp", "--mode", "codemode"], &[]).await;
    let init = code_wire.handshake().await;
    assert_eq!(init["instructions"], json!(CODE_INSTRUCTIONS));
    let response = code_wire.request("tools/list", json!({})).await;
    let names: Vec<&str> = response["result"]["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .map(|tool| tool["name"].as_str().expect("name"))
        .collect();
    assert_eq!(names, vec!["search", "execute"]);
    code_wire.close_stdin().await;
    let status = code_wire
        .wait_exit(Duration::from_secs(3))
        .await
        .expect("exit");
    assert_eq!(status.code(), Some(0));

    let code = Env::new();
    super::daemon_file::write_mode(
        &code.data.join("mcp.json"),
        br#"{"mode":"codemode"}"#,
        0o600,
    );
    let mut direct_wire = super::support::with_args(&code, &["mcp", "--mode", "direct"], &[]).await;
    let init = direct_wire.handshake().await;
    assert_eq!(init["instructions"], json!(DIRECT_INSTRUCTIONS));
    let response = direct_wire.request("tools/list", json!({})).await;
    let tools = response["result"]["tools"].as_array().expect("tools");
    let table = catalog::table();
    let expected: Vec<&str> = table.iter().map(|info| info.name).collect();
    let names: Vec<&str> = tools
        .iter()
        .map(|tool| tool["name"].as_str().expect("name"))
        .collect();
    assert_eq!(names, expected);
    direct_wire.close_stdin().await;
    let status = direct_wire
        .wait_exit(Duration::from_secs(3))
        .await
        .expect("exit");
    assert_eq!(status.code(), Some(0));
}
