use std::path::PathBuf;
use std::time::Duration;

use pasokon::client::{Agent, DaemonClient, Space};
use pasokon::mcp::{Mode, Server};
use rmcp::service::serve_server_with_ct;
use tokio_util::sync::CancellationToken;

const INTERVAL: Duration = Duration::from_millis(80);

#[test]
#[ignore]
fn serve() {
    let port_file = std::env::var("PROGRESS_HELPER_PORT").expect("port file");
    let space = std::env::var("PROGRESS_HELPER_SPACE").expect("space");
    let client = DaemonClient::new(
        Agent {
            id: "mcp-progress-test".to_string(),
            label: "MCP Progress".to_string(),
        },
        Space {
            id: Some(space),
            env: None,
            cwd: None,
        },
    );
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    runtime.block_on(async move {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let port = listener.local_addr().expect("addr").port();
        std::fs::write(&port_file, port.to_string()).expect("write port");
        let (stream, _) = listener.accept().await.expect("accept");
        let shutdown = CancellationToken::new();
        let server = Server::new(
            client,
            Mode::CodeMode,
            shutdown,
            INTERVAL,
            PathBuf::from(env!("CARGO_BIN_EXE_pasokon")),
        );
        let service_ct = CancellationToken::new();
        if let Ok(running) = serve_server_with_ct(server, stream, service_ct).await {
            let _ = running.waiting().await;
        }
    });
}
