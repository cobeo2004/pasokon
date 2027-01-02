//! The HTTPS part of the example server live test, run in its own process.

use std::sync::Arc;
use std::time::{Duration, Instant};

use pasokon::backend::SpaceBackend;
use pasokon::backend::fake::FakeBackend;
use pasokon::daemon::{Hub, RunningServer, SpaceStatus, Store, SystemClock};
use pasokon_core::{Binding, ErrorCode, Limits};
use serde_json::json;
use tempfile::TempDir;

use crate::tools::{Deploy, op, tool_ok};

const PAYLOAD_SIZE: usize = 5 * 1024 * 1024 + 13;

pub async fn run() {
    let url = std::env::var("PASOKON_EXAMPLE_TLS_URL").expect("tls url env");
    let token = std::env::var("PASOKON_EXAMPLE_TOKEN").expect("token env");
    let endpoint = pasokon::remote::address::parse(&url).expect("parse https url");
    let remote_token = pasokon::remote::RemoteToken::parse(&token).expect("parse token");
    let client = pasokon::remote::connect(&endpoint, &remote_token)
        .await
        .expect("connect over https");
    let transport = match client.transport() {
        cua_spacesd_client::transport::Transport::Native => "gRPC",
        cua_spacesd_client::transport::Transport::GrpcWeb => "gRPC-Web",
    };
    let report = std::env::var("PASOKON_EXAMPLE_TRANSPORT_FILE").expect("transport file env");
    std::fs::write(report, transport).expect("write transport report");
    println!("https transport: {transport}");
    drop(client);

    let dir = TempDir::new().expect("child temp dir");
    let workspace = dir.path().join("workspace");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let workspace = std::fs::canonicalize(workspace).expect("canonical workspace");
    let payload: Vec<u8> = (0..PAYLOAD_SIZE)
        .map(|index| ((index.wrapping_mul(31).wrapping_add(7)) % 251) as u8)
        .collect();
    std::fs::write(workspace.join("payload.bin"), &payload).expect("write payload");

    let fake = FakeBackend::new(65_536, 0);
    let hub = Hub::open(
        Arc::new(fake) as Arc<dyn SpaceBackend>,
        Store::new(dir.path().join("state.json")),
        Limits::default(),
        Arc::new(SystemClock::new()),
    )
    .await
    .expect("open hub");
    let server = RunningServer::start(Arc::clone(&hub))
        .await
        .expect("start server");
    let deploy = Deploy {
        port: server.port(),
        operator: server.operator_token().to_string(),
        agent: server.agent_token().to_string(),
    };
    let binding = Binding {
        workspace_id: "example-live".to_string(),
        name: "Example Live".to_string(),
        path: workspace.to_string_lossy().to_string(),
    };
    let id = hub
        .create_remote("Example Live", Some(binding), &url, &token)
        .await
        .expect("create remote over https");
    let view = hub
        .snapshot()
        .spaces
        .into_iter()
        .find(|view| view.id == id)
        .expect("remote view");
    assert_eq!(view.status, SpaceStatus::Running);

    let shot = tool_ok(&deploy, id, "screenshot", json!({})).await;
    assert_eq!(shot["mimeType"], "image/jpeg");
    assert!(!shot["image"].as_str().unwrap_or("").is_empty());

    let result = tool_ok(
        &deploy,
        id,
        "exec",
        json!({"command": "printf example-server-ok"}),
    )
    .await;
    assert_eq!(result["exitCode"], 0);
    assert_eq!(result["stdout"], "example-server-ok");

    let copied = tool_ok(
        &deploy,
        id,
        "fs_copy_in",
        json!({"from": "payload.bin", "to": "/home/cua/example-payload.bin"}),
    )
    .await;
    assert_eq!(copied["size"], json!(PAYLOAD_SIZE));
    let back = tool_ok(
        &deploy,
        id,
        "fs_copy_out",
        json!({"from": "/home/cua/example-payload.bin", "to": "back.bin"}),
    )
    .await;
    assert_eq!(back["size"], json!(PAYLOAD_SIZE));
    let read_back = std::fs::read(workspace.join("back.bin")).expect("read back");
    assert_eq!(read_back.len(), PAYLOAD_SIZE);
    assert_eq!(read_back, payload);

    let deleted = op(
        deploy.port,
        &deploy.operator,
        "POST",
        &format!("/v1/operator/spaces/{id}/run"),
        json!({"op": "delete"}),
    )
    .await;
    assert_eq!(deleted.status, 200, "delete: {}", deleted.text());
    let deadline = Instant::now() + Duration::from_secs(10);
    while hub.snapshot().spaces.iter().any(|view| view.id == id) {
        assert!(Instant::now() < deadline, "remote record was not removed");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    let error = hub
        .create_remote("Wrong Token", None, &url, &format!("{token}-wrong"))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert_eq!(error.message, "The computer refused the token.");

    server.stop();
}
