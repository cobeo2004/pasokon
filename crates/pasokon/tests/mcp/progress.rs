use std::time::Duration;

use pasokon::client::{Agent, DaemonClient, Space};
use pasokon::mcp::{Mode, Server};
use pasokon_core::{Owner, Private, SpaceId};
use rmcp::service::serve_server_with_ct;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream, ReadHalf, WriteHalf};
use tokio_util::sync::CancellationToken;

use super::daemon_file;
use super::harness::{self, Harness};
use super::wait::wait_until;

const INTERVAL: Duration = Duration::from_millis(80);

struct Channel {
    writer: WriteHalf<DuplexStream>,
    reader: BufReader<ReadHalf<DuplexStream>>,
    next_id: i64,
}

impl Channel {
    fn new(io: DuplexStream) -> Self {
        let (read, write) = tokio::io::split(io);
        Self {
            writer: write,
            reader: BufReader::new(read),
            next_id: 1,
        }
    }

    async fn send(&mut self, value: &Value) {
        let mut bytes = serde_json::to_vec(value).expect("JSON");
        bytes.push(b'\n');
        self.writer.write_all(&bytes).await.expect("write");
        self.writer.flush().await.expect("flush");
    }

    async fn read(&mut self, timeout: Duration) -> Option<Value> {
        let mut line = String::new();
        match tokio::time::timeout(timeout, self.reader.read_line(&mut line)).await {
            Ok(Ok(count)) if count > 0 => Some(serde_json::from_str(&line).expect("line JSON")),
            _ => None,
        }
    }

    async fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        }))
        .await;
        loop {
            let message = self.read(Duration::from_secs(5)).await.expect("response");
            if message["id"].as_i64() == Some(id) {
                return message;
            }
        }
    }

    async fn handshake(&mut self) {
        let response = self
            .request(
                "initialize",
                json!({
                    "protocolVersion": "2025-11-25",
                    "capabilities": {},
                    "clientInfo": {"name": "mcp-progress", "version": "0.1.0"}
                }),
            )
            .await;
        assert!(response.get("error").is_none(), "{response}");
        self.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
            .await;
    }

    async fn execute(&mut self, id: i64, script: &str, token: Option<&str>) {
        let mut params = json!({
            "name": "execute",
            "arguments": {"script": script, "timeoutSeconds": 30}
        });
        if let Some(token) = token
            && let Some(object) = params.as_object_mut()
        {
            object.insert("_meta".to_string(), json!({"progressToken": token}));
        }
        self.send(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": params
        }))
        .await;
    }
}

async fn start(
    harness: &Harness,
    id: SpaceId,
) -> (
    Channel,
    CancellationToken,
    tokio::task::JoinHandle<()>,
    tempfile::TempDir,
) {
    let data = tempfile::TempDir::new().expect("temp data dir");
    daemon_file::write_info(
        data.path(),
        harness.port(),
        std::process::id(),
        harness.server.agent_token(),
    );
    let client = DaemonClient::with_data_dir(
        Agent {
            id: "mcp-progress-test".to_string(),
            label: "MCP Progress".to_string(),
        },
        Space {
            id: Some(id.to_string()),
            env: None,
            cwd: None,
        },
        |_| None,
        data.path().to_path_buf(),
    );
    let (server_io, client_io) = tokio::io::duplex(1024 * 1024);
    let shutdown = CancellationToken::new();
    let server = Server::new(client, Mode::CodeMode, shutdown.clone(), INTERVAL);
    let service_ct = CancellationToken::new();
    let cancel = service_ct.clone();
    let service = tokio::spawn(async move {
        if let Ok(running) = serve_server_with_ct(server, server_io, cancel).await {
            let _ = running.waiting().await;
        }
    });
    let channel = Channel::new(client_io);
    (channel, shutdown, service, data)
}

fn report(response: &Value) -> Value {
    let text = response["result"]["content"][0]["text"]
        .as_str()
        .expect("report text");
    serde_json::from_str(text).expect("report JSON")
}

fn is_progress(message: &Value) -> bool {
    message["method"] == json!("notifications/progress")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn progress_comes_with_a_token_with_messages_and_not_without_one() {
    let harness = harness::start().await;
    let id = harness.create_space("Desk").await;
    let (mut channel, shutdown, service, _data) = start(&harness, id).await;
    channel.handshake().await;

    let script = "await sleep(200);\nreturn await pasokon.requestHumanTakeover({ reason: 'help', timeoutSeconds: 30 });";
    channel.execute(10, script, Some("tok-1")).await;
    let first = channel
        .read(Duration::from_secs(3))
        .await
        .expect("running progress");
    assert!(is_progress(&first), "{first}");
    assert_eq!(first["params"]["progressToken"], json!("tok-1"));
    assert!(first["params"]["progress"].is_number(), "{first}");
    assert_eq!(first["params"]["message"], json!("Running."));

    wait_until(
        || async {
            harness
                .hub
                .snapshot()
                .spaces
                .into_iter()
                .find(|space| space.id == id)
                .filter(|space| space.lease.owner == Owner::AgentRequestedHuman)
                .map(|_| ())
        },
        Duration::from_secs(3),
    )
    .await;
    let taken = harness.hub.take(id).await.expect("take");
    tokio::time::sleep(Duration::from_millis(200)).await;
    harness
        .hub
        .hand_back(id, taken.epoch, Some(Private::new("done")))
        .expect("hand back");

    let mut progress = vec![first];
    let response = loop {
        let message = channel
            .read(Duration::from_secs(5))
            .await
            .expect("progress or response");
        if message["id"].as_i64() == Some(10) {
            break message;
        }
        if is_progress(&message) {
            progress.push(message);
        }
    };
    assert!(
        progress
            .iter()
            .any(|item| item["params"]["message"] == json!("Waiting for a person.")),
        "{progress:?}"
    );
    for item in &progress {
        assert_eq!(item["params"]["progressToken"], json!("tok-1"));
        assert!(item["params"]["progress"].is_number(), "{item}");
        assert!(item.get("id").is_none(), "{item}");
    }
    let value = report(&response);
    assert_eq!(value["ok"], json!(true), "{value}");
    assert_eq!(
        value["result"],
        json!({"handedBack": true, "humanNote": "done"})
    );
    assert!(
        channel.read(Duration::from_millis(200)).await.is_none(),
        "progress continued after the run"
    );

    channel
        .execute(11, "await sleep(350); return 'done';", None)
        .await;
    let response = loop {
        let message = channel
            .read(Duration::from_secs(5))
            .await
            .expect("response");
        assert!(
            !is_progress(&message),
            "progress without a token: {message}"
        );
        if message["id"].as_i64() == Some(11) {
            break message;
        }
    };
    assert_eq!(report(&response)["result"], json!("done"));

    shutdown.cancel();
    service.abort();
}
