use std::path::Path;
use std::process::Command;
use std::time::Duration;

use pasokon_core::{Limits, SpaceId};
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::setup;
use crate::tools::{self, Deploy, start_daemon, tool, tool_ok, wait_space};

const TOO_LARGE: &str = "The file is too large.";
const TEN_MIB: usize = 10 * 1024 * 1024;

async fn create_bound(deploy: &Deploy, workspace: &Path) -> SpaceId {
    let created = tools::op(
        deploy.port,
        &deploy.operator,
        "POST",
        "/v1/operator/spaces",
        json!({
            "name": "Live Files",
            "workspace": {
                "id": "live-files",
                "name": "Live Files",
                "path": workspace.to_string_lossy(),
            }
        }),
    )
    .await;
    assert_eq!(created.status, 200, "create: {}", created.text());
    let value = created.json();
    SpaceId::parse(value["spaceId"].as_str().expect("spaceId")).expect("space id")
}

fn host_sha(path: &Path) -> String {
    for (program, args) in [("shasum", vec!["-a", "256"]), ("sha256sum", Vec::new())] {
        if let Ok(output) = Command::new(program).args(&args).arg(path).output()
            && output.status.success()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            if let Some(token) = text.split_whitespace().next() {
                return token.to_string();
            }
        }
    }
    panic!("no sha256 tool on this host");
}

async fn guest_sha(deploy: &Deploy, id: SpaceId, path: &str) -> String {
    let command = format!(
        "if command -v sha256sum >/dev/null 2>&1; then sha256sum '{path}'; else shasum -a 256 '{path}'; fi"
    );
    let result = tool_ok(deploy, id, "exec", json!({"command": command})).await;
    assert_eq!(result["exitCode"], 0, "{result}");
    result["stdout"]
        .as_str()
        .unwrap_or("")
        .split_whitespace()
        .next()
        .expect("sha line")
        .to_string()
}

async fn expect_too_large(deploy: &Deploy, id: SpaceId, name: &str, args: Value) {
    let response = tool(deploy, id, name, args).await;
    assert_eq!(response.status, 413, "body: {}", response.text());
    assert_eq!(
        response.json(),
        json!({"error": {"code": "file_too_large", "message": TOO_LARGE}})
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs Docker and a private CUA_HOME"]
async fn live_files_and_copies_work_on_a_real_desktop() {
    setup::with_live(|env| async move {
        let temp = TempDir::new().expect("temp data dir");
        let state_path = temp.path().join("state.json");
        let workspace = temp.path().join("workspace");
        std::fs::create_dir_all(&workspace).expect("workspace dir");
        let limits = Limits {
            memory_mb: 1024,
            ..Limits::default()
        };
        let (deploy, hub, server) = start_daemon(&env.backend, &state_path, limits).await;
        let id = create_bound(&deploy, &workspace).await;
        wait_space(&deploy, id, "running").await;

        let name = "größe datei.txt";
        let content = "Grüße von der Brücke\n";
        let written = tool_ok(
            &deploy,
            id,
            "fs_write",
            json!({"path": format!("/home/cua/pasokon-live/{name}"), "content": content}),
        )
        .await;
        assert_eq!(written["size"], content.len(), "{written}");
        let read = tool_ok(
            &deploy,
            id,
            "fs_read",
            json!({"path": format!("/home/cua/pasokon-live/{name}")}),
        )
        .await;
        assert_eq!(read["content"], content);
        assert_eq!(read["encoding"], "utf8");
        assert_eq!(read["size"], content.len());
        let listed = tool_ok(
            &deploy,
            id,
            "fs_list",
            json!({"path": "/home/cua/pasokon-live"}),
        )
        .await;
        let entries = listed["entries"].as_array().expect("entries");
        let found = entries
            .iter()
            .find(|entry| entry["name"] == name)
            .expect("umlaut entry");
        assert_eq!(found["type"], "file");
        assert_eq!(found["size"], content.len());
        assert!(found["modifiedAt"].is_number() || found["modifiedAt"].is_null());

        let denied = tool(&deploy, id, "fs_read", json!({"path": "/etc/shadow"})).await;
        assert_eq!(denied.status, 400, "body: {}", denied.text());
        assert_eq!(
            denied.json(),
            json!({"error": {"code": "invalid_input", "message": "The desktop does not allow that."}})
        );

        let mut data = vec![0u8; TEN_MIB];
        for (index, byte) in data.iter_mut().enumerate() {
            *byte = ((index.wrapping_mul(31).wrapping_add(7)) % 251) as u8;
        }
        let input = workspace.join("ten.bin");
        std::fs::write(&input, &data).expect("host ten");
        let wanted = host_sha(&input);
        let copied = tool_ok(
            &deploy,
            id,
            "fs_copy_in",
            json!({"from": "ten.bin", "to": "/home/cua/ten.bin"}),
        )
        .await;
        assert_eq!(copied["size"], TEN_MIB as u64, "{copied}");
        assert_eq!(guest_sha(&deploy, id, "/home/cua/ten.bin").await, wanted);
        let copied = tool_ok(
            &deploy,
            id,
            "fs_copy_out",
            json!({"from": "/home/cua/ten.bin", "to": "out.bin"}),
        )
        .await;
        assert_eq!(copied["size"], TEN_MIB as u64, "{copied}");
        let output = workspace.join("out.bin");
        assert_eq!(host_sha(&output), wanted);
        assert_eq!(std::fs::read(&output).expect("out bytes"), data);

        let over = workspace.join("over.bin");
        std::fs::write(&over, vec![1u8; TEN_MIB + 1]).expect("host over");
        expect_too_large(
            &deploy,
            id,
            "fs_copy_in",
            json!({"from": "over.bin", "to": "/home/cua/over.bin"}),
        )
        .await;
        let made = tool_ok(
            &deploy,
            id,
            "exec",
            json!({"command": "dd if=/dev/zero of=/home/cua/over.bin bs=1 count=0 seek=10485761 2>/dev/null"}),
        )
        .await;
        assert_eq!(made["exitCode"], 0, "{made}");
        expect_too_large(
            &deploy,
            id,
            "fs_copy_out",
            json!({"from": "/home/cua/over.bin", "to": "over-out.bin"}),
        )
        .await;
        assert!(!workspace.join("over-out.bin").exists());

        server.stop();
        server.wait().await;
        hub.close(Duration::from_secs(2)).await;
    })
    .await;
}
