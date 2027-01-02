mod https;
pub(crate) mod support;

use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::FutureExt as _;
use pasokon::backend::SpaceBackend;
use pasokon::backend::cua::create::DESKTOP_IMAGE;
use pasokon::backend::fake::FakeBackend;
use pasokon::daemon::{Hub, RunningServer, SpaceStatus, Store, SystemClock};
use pasokon_core::Limits;
use serde_json::json;
use tempfile::TempDir;

use crate::tools::{Deploy, op};
use crate::viewer_support::{form_window, open_stream, send, wait_entry};
use support::{
    Server, compose_command, curl_config_status, curl_status, example_compose, output_text,
    run_command,
};

const TEXT: &str = "hello live";

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs Docker"]
async fn live_example_server_works() {
    if std::env::var_os("PASOKON_EXAMPLE_CHILD").is_some() {
        https::run().await;
        return;
    }
    let handle = tokio::spawn(async move {
        let server = Server::new();
        let body = std::panic::AssertUnwindSafe(parent_body(&server))
            .catch_unwind()
            .await;
        let cleanup = server.cleanup_and_verify().await;
        (body, cleanup)
    });
    let (body, cleanup) = handle.await.expect("example server task");
    match body {
        Ok(()) => {
            if let Err(error) = cleanup {
                panic!("example server cleanup failed: {error}");
            }
        }
        Err(payload) => {
            if let Err(error) = cleanup {
                eprintln!("example server cleanup also failed: {error}");
            }
            std::panic::resume_unwind(payload);
        }
    }
}

async fn parent_body(server: &Server) {
    check_config(server).await;

    let up = server.run(&["up", "-d", "--wait"], "compose up").await;
    assert!(
        up.status.success(),
        "compose up failed: {}",
        output_text(&up)
    );
    let tls_port = server.caddy_port(443).await;
    let http_port = server.caddy_port(8080).await;
    let root_cert = read_root_cert(server).await;
    let https_url = format!("https://localhost:{tls_port}");
    let http_url = format!("http://127.0.0.1:{http_port}");

    run_https_child(server, &https_url, &root_cert).await;
    run_http_daemon(server, &http_url).await;
    check_closed_sites(&https_url, &http_url, &root_cert).await;
    check_port_3211().await;
    check_logs(server, &https_url, &root_cert).await;
}

async fn check_config(server: &Server) {
    let token = server.token();
    let example = server.example();
    let fixture = server.fixture();

    let mut cmd = compose_command(&[example], None, server.env_file());
    cmd.env("DOMAIN", "computer.example.com")
        .env("CUA_ENV_TOKEN", token)
        .args(["config", "--format", "json"]);
    let output = run_command(cmd, "compose config").await;
    assert!(
        output.status.success(),
        "compose config failed: {}",
        output_text(&output)
    );
    let config: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("compose config json");
    assert_eq!(config["name"].as_str(), Some("pasokon-remote"));
    assert_eq!(
        config["services"]["desktop"]["image"].as_str(),
        Some(DESKTOP_IMAGE)
    );
    assert!(
        config["services"]["desktop"].get("ports").is_none(),
        "desktop publishes ports"
    );
    let ports = config["services"]["caddy"]["ports"]
        .as_array()
        .expect("caddy ports");
    let mut published: Vec<u16> = ports
        .iter()
        .filter_map(|port| port["published"].as_str()?.parse::<u16>().ok())
        .collect();
    published.sort_unstable();
    assert_eq!(published, vec![80, 443]);

    let mut cmd = compose_command(
        &[example, fixture],
        Some(server.project()),
        server.env_file(),
    );
    cmd.env("DOMAIN", "computer.example.com")
        .env("CUA_ENV_TOKEN", token)
        .env("DESKTOP_MEMORY", "2g")
        .args(["config", "--format", "json"]);
    let output = run_command(cmd, "test compose config").await;
    assert!(
        output.status.success(),
        "test compose config failed: {}",
        output_text(&output)
    );
    let config: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("test compose config json");
    assert_eq!(
        config["services"]["desktop"]["image"].as_str(),
        Some(DESKTOP_IMAGE)
    );
    assert!(config["services"]["desktop"].get("ports").is_none());
    let ports = config["services"]["caddy"]["ports"]
        .as_array()
        .expect("test caddy ports");
    assert_eq!(ports.len(), 2);
    for port in ports {
        assert_eq!(port["host_ip"].as_str(), Some("127.0.0.1"));
    }
    let mut targets: Vec<u16> = ports
        .iter()
        .filter_map(|port| port["target"].as_u64().map(|value| value as u16))
        .collect();
    targets.sort_unstable();
    assert_eq!(targets, vec![443, 8080]);
    for network in ["edge", "desktop"] {
        assert!(
            config["networks"][network].get("driver_opts").is_none(),
            "test override keeps the fixed bridge name of {network}"
        );
    }
    let volumes = config["services"]["caddy"]["volumes"]
        .as_array()
        .expect("caddy volumes");
    assert!(volumes.iter().any(|volume| {
        volume["source"]
            .as_str()
            .is_some_and(|source| source.ends_with("tests/fixtures/example-server/Caddyfile"))
    }));

    let empty_token = server.temp_path("empty-token.env");
    std::fs::write(
        &empty_token,
        "DOMAIN=computer.example.com\nCUA_ENV_TOKEN=\n",
    )
    .expect("write empty token env");
    check_config_fails(&empty_token, "Put a token in .env. See README.md").await;

    let empty_domain = server.temp_path("empty-domain.env");
    std::fs::write(&empty_domain, "DOMAIN=\nCUA_ENV_TOKEN=made-up-token\n")
        .expect("write empty domain env");
    check_config_fails(&empty_domain, "Put your domain in .env. See README.md").await;
}

async fn check_config_fails(env_file: &Path, message: &str) {
    let example = example_compose();
    let mut cmd = compose_command(&[&example], None, env_file);
    cmd.args(["config", "--format", "json"]);
    let output = run_command(cmd, "compose config failure").await;
    assert!(
        !output.status.success(),
        "compose config unexpectedly succeeded"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(message),
        "compose config stderr missing {message:?}: {stderr}"
    );
}

async fn read_root_cert(server: &Server) -> std::path::PathBuf {
    let path = server.temp_path("caddy-root.pem");
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let output = server
            .run(
                &[
                    "exec",
                    "-T",
                    "caddy",
                    "cat",
                    "/data/caddy/pki/authorities/local/root.crt",
                ],
                "read caddy root",
            )
            .await;
        let text = String::from_utf8_lossy(&output.stdout);
        if output.status.success() && text.contains("BEGIN CERTIFICATE") {
            std::fs::write(&path, &output.stdout).expect("write root cert");
            return path;
        }
        assert!(
            Instant::now() < deadline,
            "caddy root certificate did not appear"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

async fn run_https_child(server: &Server, https_url: &str, root_cert: &Path) {
    let exe = std::env::current_exe().expect("current test exe");
    let transport_file = server.temp_path("https-transport.txt");
    let mut cmd = tokio::process::Command::new(exe);
    cmd.args([
        "--ignored",
        "--exact",
        "example_server::live_example_server_works",
        "--nocapture",
        "--test-threads=1",
    ])
    .env("PASOKON_EXAMPLE_CHILD", "1")
    .env("PASOKON_EXAMPLE_TLS_URL", https_url)
    .env("PASOKON_EXAMPLE_TOKEN", server.token())
    .env("PASOKON_EXAMPLE_TRANSPORT_FILE", &transport_file)
    .env("SSL_CERT_FILE", root_cert)
    .env_remove("SSL_CERT_DIR")
    .stdin(Stdio::null())
    .kill_on_drop(true);
    let output = run_command(cmd, "https child test").await;
    assert!(
        output.status.success(),
        "https child failed: {}",
        output_text(&output)
    );
    let transport = std::fs::read_to_string(&transport_file).unwrap_or_default();
    let transport = transport.trim();
    assert!(
        transport == "gRPC" || transport == "gRPC-Web",
        "child did not report its transport: {transport:?}"
    );
    eprintln!("example server over https used: {transport}");
}

async fn run_http_daemon(server: &Server, http_url: &str) {
    let dir = TempDir::new().expect("daemon data dir");
    let fake = FakeBackend::new(65_536, 0);
    let hub = Hub::open(
        Arc::new(fake) as Arc<dyn SpaceBackend>,
        Store::new(dir.path().join("state.json")),
        Limits::default(),
        Arc::new(SystemClock::new()),
    )
    .await
    .expect("open hub");
    let daemon = RunningServer::start(Arc::clone(&hub))
        .await
        .expect("start server");
    let deploy = Deploy {
        port: daemon.port(),
        operator: daemon.operator_token().to_string(),
        agent: daemon.agent_token().to_string(),
    };
    let added = op(
        deploy.port,
        &deploy.operator,
        "POST",
        "/v1/operator/spaces",
        json!({
            "name": "Example Remote",
            "workspace": null,
            "remote": {"url": http_url, "token": server.token()},
        }),
    )
    .await;
    assert_eq!(added.status, 200, "add remote: {}", added.text());
    let id = pasokon_core::SpaceId::parse(added.json()["spaceId"].as_str().expect("spaceId"))
        .expect("space id");
    let view = hub
        .snapshot()
        .spaces
        .into_iter()
        .find(|view| view.id == id)
        .expect("remote view");
    assert_eq!(view.status, SpaceStatus::Running);

    let endpoint = pasokon::remote::address::parse(http_url).expect("parse http url");
    let remote_token = pasokon::remote::RemoteToken::parse(server.token()).expect("parse token");
    let raw = pasokon::remote::connect(&endpoint, &remote_token)
        .await
        .expect("connect http remote");
    let started = raw
        .run(
            cua_spacesd_client::Command::new("cua-fixtures")
                .arg("start")
                .arg("form")
                .timeout(Duration::from_secs(20)),
        )
        .await
        .expect("start fixture");
    assert!(
        started.success(),
        "fixture failed: {} {}",
        started.stdout_str(),
        started.stderr_str()
    );
    let _ = form_window(&raw).await;

    let (mut stream, viewer_id) = open_stream(deploy.port, &deploy.operator, id, "panel").await;
    let frame = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            let record = stream.record().await.expect("viewer record");
            if record.kind() == "frame" {
                return record;
            }
        }
    })
    .await
    .expect("a picture arrives");
    assert_eq!(frame.header["codec"], "h264");
    assert!(!frame.payload.is_empty());

    let take = op(
        deploy.port,
        &deploy.operator,
        "POST",
        &format!("/v1/operator/spaces/{id}/take"),
        json!({}),
    )
    .await;
    assert_eq!(take.status, 200, "take: {}", take.text());
    let epoch = take.json()["lease"]["epoch"].as_u64().expect("epoch");

    let displays = raw.displays().await.expect("displays");
    let bounds = displays
        .iter()
        .find(|display| display.primary)
        .and_then(|display| display.bounds)
        .expect("primary bounds");
    let (width, height) = (bounds.width, bounds.height);
    let (_window, fx, fy) = form_window(&raw).await;
    let (cx, cy) = (fx + 210.0, fy + 30.0);
    send(
        deploy.port,
        &deploy.operator,
        &viewer_id,
        epoch,
        json!([
            {"kind":"move","x":cx / width,"y":cy / height,"mods":[]},
            {"kind":"button","button":"left","down":true,"x":cx / width,"y":cy / height,"mods":[]},
            {"kind":"button","button":"left","down":false,"x":cx / width,"y":cy / height,"mods":[]},
        ]),
    )
    .await;
    let mut events = Vec::new();
    for ch in TEXT.chars() {
        let code = if ch == ' ' {
            "Space".to_string()
        } else {
            format!("Key{}", ch.to_ascii_uppercase())
        };
        let key = ch.to_string();
        events
            .push(json!({"kind":"key","key":key,"code":code,"down":true,"repeat":false,"mods":[]}));
        events.push(
            json!({"kind":"key","key":key,"code":code,"down":false,"repeat":false,"mods":[]}),
        );
    }
    send(
        deploy.port,
        &deploy.operator,
        &viewer_id,
        epoch,
        serde_json::Value::Array(events),
    )
    .await;
    wait_entry(&raw, TEXT).await;

    let hand = op(
        deploy.port,
        &deploy.operator,
        "POST",
        &format!("/v1/operator/spaces/{id}/hand-back"),
        json!({"epoch": epoch, "note": ""}),
    )
    .await;
    assert_eq!(hand.status, 200, "hand back: {}", hand.text());
    drop(stream);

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
    daemon.stop();
    daemon.wait().await;
}

async fn check_closed_sites(https_url: &str, http_url: &str, root_cert: &Path) {
    for (label, base, cacert) in [
        ("https", https_url, Some(root_cert)),
        ("http", http_url, None),
    ] {
        for path in ["/", "/viewer/", "/mcp", "/files"] {
            let url = format!("{base}{path}");
            let status = curl_status(&url, cacert).await;
            assert_eq!(status, 404, "{label} {path}");
        }
    }
}

async fn check_port_3211() {
    let reached = tokio::time::timeout(
        Duration::from_millis(500),
        tokio::net::TcpStream::connect(("127.0.0.1", 3211)),
    )
    .await;
    assert!(
        !matches!(reached, Ok(Ok(_))),
        "port 3211 is reachable from this Mac"
    );
}

async fn check_logs(server: &Server, https_url: &str, root_cert: &Path) {
    let stop = server
        .run(&["stop", "desktop"], "compose stop desktop")
        .await;
    assert!(
        stop.status.success(),
        "stop desktop failed: {}",
        output_text(&stop)
    );
    let config = server.temp_path("log-call.curl");
    let text = format!(
        "silent\nshow-error\noutput = \"/dev/null\"\nwrite-out = \"%{{http_code}}\"\ncacert = \"{}\"\nrequest = \"POST\"\nheader = \"content-type: application/grpc\"\nheader = \"authorization: Bearer {}\"\nheader = \"x-cua-env-authorization: Bearer {}\"\ndata = \"\"\nurl = \"{https_url}/cua.env.v1.SystemService/GetCapabilities\"\n",
        root_cert.display(),
        server.token(),
        server.token()
    );
    std::fs::write(&config, text).expect("write curl config");
    let status = curl_config_status(&config).await;
    assert_eq!(status, 502, "stopped desktop call status");
    let media = format!("{https_url}/media?ticket=secret-ticket");
    let status = curl_status(&media, Some(root_cert)).await;
    assert_eq!(status, 502, "stopped desktop media status");
    tokio::time::sleep(Duration::from_millis(300)).await;
    let logs_out = server.run(&["logs", "caddy"], "compose logs caddy").await;
    assert!(
        logs_out.status.success(),
        "compose logs failed: {}",
        output_text(&logs_out)
    );
    let logs = format!(
        "{}{}",
        String::from_utf8_lossy(&logs_out.stdout),
        String::from_utf8_lossy(&logs_out.stderr)
    );
    assert!(
        logs.contains("\"level\":\"error\""),
        "caddy logged no errors for the stopped desktop"
    );
    assert!(!logs.contains(server.token()), "caddy log holds the token");
    assert!(
        !logs.contains("secret-ticket"),
        "caddy log holds the media ticket"
    );
}
