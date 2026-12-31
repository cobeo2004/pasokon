use std::process::Stdio;
use std::time::Duration;

use pasokon_core::{Owner, Private, SpaceId};
use serde_json::{Value, json};
use tokio::io::{
    AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader, ReadHalf, WriteHalf,
};

use super::daemon_file;
use super::harness::{self, Harness};
use super::wait::wait_until;

struct Channel<S> {
    writer: WriteHalf<S>,
    reader: BufReader<ReadHalf<S>>,
    next_id: i64,
}

impl<S: AsyncRead + AsyncWrite + Unpin> Channel<S> {
    fn new(io: S) -> Self {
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

struct Helper {
    child: std::process::Child,
    _home: tempfile::TempDir,
}

impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

async fn start(harness: &Harness, id: SpaceId) -> (Channel<tokio::net::TcpStream>, Helper) {
    let temp = tempfile::TempDir::new().expect("temp home");
    let home = temp.path().join("home");
    let data = daemon_file::data_dir(&home);
    daemon_file::write_info(
        &data,
        harness.port(),
        std::process::id(),
        harness.server.agent_token(),
    );
    let port_file = temp.path().join("port");
    let exe = std::env::current_exe().expect("test executable");
    let child = std::process::Command::new(exe)
        .env("HOME", &home)
        .env_remove("PASOKON_TOKEN")
        .env("PROGRESS_HELPER_PORT", &port_file)
        .env("PROGRESS_HELPER_SPACE", id.to_string())
        .args([
            "--exact",
            "progress_helper::serve",
            "--ignored",
            "--test-threads=1",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn progress helper");
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    let port = loop {
        if let Ok(text) = std::fs::read_to_string(&port_file)
            && let Ok(port) = text.trim().parse::<u16>()
        {
            break port;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "progress helper did not start"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    let stream = loop {
        match tokio::net::TcpStream::connect(("127.0.0.1", port)).await {
            Ok(stream) => break stream,
            Err(_) if tokio::time::Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            Err(_) => panic!("cannot connect to progress helper"),
        }
    };
    let mut channel = Channel::new(stream);
    channel.handshake().await;
    (channel, Helper { child, _home: temp })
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
    let (mut channel, _helper) = start(&harness, id).await;

    let script = "await sleep(200);\nreturn await pasokon.requestHumanTakeover({ reason: 'help', timeoutSeconds: 30 });";
    channel.execute(10, script, Some("tok-1")).await;
    let first = channel
        .read(Duration::from_secs(10))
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
        Duration::from_secs(15),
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
            .read(Duration::from_secs(15))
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
            .read(Duration::from_secs(15))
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
}
