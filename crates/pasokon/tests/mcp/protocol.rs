use std::time::Duration;

use pasokon::catalog;
use serde_json::{Value, json};

use super::support::{Env, Wire};

fn meta() -> Value {
    json!({
        "_meta": {
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientInfo": {"name": "probe", "version": "1"},
            "io.modelcontextprotocol/clientCapabilities": {}
        }
    })
}

fn assert_modern(result: &Value, what: &str) {
    assert_eq!(result["resultType"], json!("complete"), "{what}: {result}");
    assert_eq!(result["ttlMs"], json!(0), "{what}: {result}");
    assert_eq!(result["cacheScope"], json!("private"), "{what}: {result}");
}

fn content_text(response: &Value) -> String {
    let content = response["result"]["content"].as_array().expect("content");
    assert_eq!(content.len(), 1, "{response}");
    content[0]["text"].as_str().expect("text").to_string()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn inline_2026_requests_carry_the_required_fields_in_both_modes() {
    let env = Env::new();
    for (mode, args, expected) in [
        ("codemode", vec!["mcp"], vec!["search", "execute"]),
        (
            "direct",
            vec!["mcp", "--mode", "direct"],
            catalog::table().iter().map(|info| info.name).collect(),
        ),
    ] {
        let mut wire = Wire::start(&env, &args, &[]).await;
        let discovered = wire.request("server/discover", meta()).await;
        assert!(
            discovered.get("error").is_none(),
            "{mode} discover: {discovered}"
        );
        assert_modern(&discovered["result"], &format!("{mode} discover"));
        assert!(
            discovered["result"]["supportedVersions"]
                .as_array()
                .expect("supportedVersions")
                .contains(&json!("2026-07-28")),
            "{mode}: {discovered}"
        );

        let listed = wire.request("tools/list", meta()).await;
        assert!(listed.get("error").is_none(), "{mode} list: {listed}");
        assert_modern(&listed["result"], &format!("{mode} tools/list"));
        let names: Vec<&str> = listed["result"]["tools"]
            .as_array()
            .expect("tools")
            .iter()
            .map(|tool| tool["name"].as_str().expect("name"))
            .collect();
        assert_eq!(names, expected, "{mode}");

        if mode == "codemode" {
            let searched = wire
                .request(
                    "tools/call",
                    json!({
                        "name": "search",
                        "arguments": {},
                        "_meta": meta()["_meta"].clone()
                    }),
                )
                .await;
            assert!(searched.get("error").is_none(), "search call: {searched}");
            assert_eq!(
                searched["result"]["resultType"],
                json!("complete"),
                "{searched}"
            );
            assert_eq!(searched["result"]["isError"], json!(false), "{searched}");
            assert!(
                content_text(&searched).starts_with("control: spaceList"),
                "{searched}"
            );
        }

        wire.close_stdin().await;
        let status = wire.wait_exit(Duration::from_secs(3)).await.expect("exit");
        assert_eq!(status.code(), Some(0), "{mode}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn old_handshakes_still_list_the_same_tools() {
    let env = Env::new();
    for version in ["2025-11-25", "2025-06-18"] {
        for (mode, args, expected) in [
            ("codemode", vec!["mcp"], vec!["search", "execute"]),
            (
                "direct",
                vec!["mcp", "--mode", "direct"],
                catalog::table().iter().map(|info| info.name).collect(),
            ),
        ] {
            let mut wire = Wire::start(&env, &args, &[]).await;
            let initialized = wire
                .request(
                    "initialize",
                    json!({
                        "protocolVersion": version,
                        "capabilities": {},
                        "clientInfo": {"name": "mcp-test", "version": "0.1.0"}
                    }),
                )
                .await;
            assert!(
                initialized.get("error").is_none(),
                "{version} {mode} initialize: {initialized}"
            );
            wire.notify("notifications/initialized", None).await;
            let listed = wire.request("tools/list", json!({})).await;
            assert!(
                listed.get("error").is_none(),
                "{version} {mode} list: {listed}"
            );
            let names: Vec<&str> = listed["result"]["tools"]
                .as_array()
                .expect("tools")
                .iter()
                .map(|tool| tool["name"].as_str().expect("name"))
                .collect();
            assert_eq!(names, expected, "{version} {mode}");
            assert!(
                listed["result"].get("resultType").is_none(),
                "{version} {mode}: {listed}"
            );

            wire.close_stdin().await;
            let status = wire.wait_exit(Duration::from_secs(3)).await.expect("exit");
            assert_eq!(status.code(), Some(0), "{version} {mode}");
        }
    }
}
