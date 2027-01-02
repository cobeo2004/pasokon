use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use cua_spacesd_client::{Command as CuaCommand, SpacesdClient, UploadOptions};
use pasokon::backend::SpaceBackend;
use pasokon::backend::cua::DockerBackend;
use pasokon::daemon::{Hub, Store, SystemClock};
use pasokon_core::{Guest, Limits, SpaceId};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::setup;

const PROBE_PY: &str = r#"
import json, socket, sys, threading

def probe(host, port, timeout=2.0):
    result = {"ok": False, "connected": False, "body": "", "detail": ""}
    try:
        sock = socket.create_connection((host, port), timeout=timeout)
    except Exception as error:
        result["detail"] = type(error).__name__
        return result
    result["connected"] = True
    sock.settimeout(timeout)
    try:
        request = ("GET / HTTP/1.1\r\nHost: %s\r\nConnection: close\r\n\r\n" % host).encode()
        sock.sendall(request)
        data = b""
        while len(data) < 65536:
            try:
                chunk = sock.recv(4096)
            except socket.timeout:
                break
            if not chunk:
                break
            data += chunk
        if b"\r\n\r\n" in data:
            head, body = data.split(b"\r\n\r\n", 1)
            result["ok"] = head.startswith(b"HTTP/1.1 200")
            result["body"] = body.decode("utf-8", "replace")
        else:
            result["detail"] = data[:200].decode("utf-8", "replace")
    except Exception as error:
        result["detail"] = type(error).__name__
    finally:
        try:
            sock.close()
        except Exception:
            pass
    return result

def internet():
    details = {}
    for host, port in [("example.com", 80), ("1.1.1.1", 443), ("example.com", 443)]:
        key = "%s:%d" % (host, port)
        try:
            sock = socket.create_connection((host, port), timeout=5.0)
            if port == 80:
                sock.settimeout(5.0)
                sock.sendall(b"GET / HTTP/1.0\r\nHost: example.com\r\n\r\n")
                details[key] = len(sock.recv(256)) > 0
            else:
                details[key] = True
            sock.close()
            if details[key]:
                return {"ok": True, "detail": details}
        except Exception as error:
            details[key] = type(error).__name__
    return {"ok": False, "detail": details}

def main():
    mode = sys.argv[1]
    if mode == "internet":
        print(json.dumps(internet()))
        return
    targets = json.loads(sys.argv[2])
    out = {}
    threads = []
    def run(key, host, port):
        out[key] = probe(host, int(port))
    for key, host, port in targets:
        thread = threading.Thread(target=run, args=(key, host, port))
        thread.start()
        threads.append(thread)
    for thread in threads:
        thread.join()
    print(json.dumps(out))

main()
"#;

const HOLD_PY: &str = r#"
import json, os, socket, sys, time

port = int(sys.argv[1]); ready_path = sys.argv[2]; go_path = sys.argv[3]
result_path = sys.argv[4]; marker = sys.argv[5].encode()
hosts = ["host.docker.internal", "localhost"]
sockets = {}
ready = {}

def read_until(sock, needle, limit=8192):
    data = b""
    sock.settimeout(5.0)
    while needle not in data and len(data) < limit:
        try:
            chunk = sock.recv(4096)
        except socket.timeout:
            break
        if not chunk:
            break
        data += chunk
    return data

def atomic_write(path, value):
    temp = path + ".tmp"
    with open(temp, "w") as handle:
        json.dump(value, handle)
    os.replace(temp, path)

for host in hosts:
    sock = None
    detail = ""
    deadline = time.time() + 5.0
    while time.time() < deadline:
        try:
            sock = socket.create_connection((host, port), timeout=2.0)
            break
        except Exception as error:
            detail = type(error).__name__
            time.sleep(0.1)
    if sock is None:
        ready[host] = {"ok": False, "detail": detail}
        continue
    try:
        sock.sendall(b"GET /one HTTP/1.1\r\nHost: x\r\nConnection: keep-alive\r\n\r\n")
        data = read_until(sock, marker)
        ready[host] = {"ok": marker in data, "bytes": len(data), "detail": data[:120].decode("latin1")}
    except Exception as error:
        ready[host] = {"ok": False, "detail": type(error).__name__}
    sockets[host] = sock
atomic_write(ready_path, ready)

deadline = time.time() + 30.0
while not os.path.exists(go_path) and time.time() < deadline:
    time.sleep(0.05)

result = {}
for host in hosts:
    sock = sockets.get(host)
    if sock is None:
        result[host] = {"received": False, "bytes": 0, "detail": "no held socket"}
        continue
    detail = ""
    sent = False
    try:
        sock.sendall(b"GET /two HTTP/1.1\r\nHost: x\r\nConnection: keep-alive\r\n\r\n")
        sent = True
    except Exception as error:
        detail = "send:" + type(error).__name__
    data = b""
    if sent:
        sock.settimeout(2.0)
        try:
            data = sock.recv(4096)
        except socket.timeout:
            detail = detail or "timeout"
        except Exception as error:
            detail = detail or ("recv:" + type(error).__name__)
    result[host] = {
        "received": len(data) > 0,
        "bytes": len(data),
        "detail": detail,
        "data": data[:120].decode("latin1"),
    }
atomic_write(result_path, result)
"#;

async fn bind_in_range() -> (TcpListener, u16) {
    for port in 20000..40000 {
        if let Ok(listener) = TcpListener::bind(("127.0.0.1", port)).await {
            return (listener, port);
        }
    }
    panic!("no free port in 20000..40000 on 127.0.0.1");
}

async fn marker_server(marker: &'static str) -> (u16, tokio::task::JoinHandle<()>) {
    let (listener, port) = bind_in_range().await;
    let task = tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let mut stream = stream;
                loop {
                    let mut buf = Vec::new();
                    let mut chunk = [0u8; 512];
                    loop {
                        match stream.read(&mut chunk).await {
                            Ok(0) => return,
                            Ok(n) => {
                                buf.extend_from_slice(&chunk[..n]);
                                if buf.windows(4).any(|window| window == b"\r\n\r\n") {
                                    break;
                                }
                                if buf.len() > 64 * 1024 {
                                    return;
                                }
                            }
                            Err(_) => return,
                        }
                    }
                    let close = String::from_utf8_lossy(&buf)
                        .to_ascii_lowercase()
                        .contains("connection: close");
                    let connection = if close { "close" } else { "keep-alive" };
                    let response = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: {}\r\n\r\n{}",
                        marker.len(),
                        connection,
                        marker
                    );
                    if stream.write_all(response.as_bytes()).await.is_err() {
                        return;
                    }
                    if close {
                        return;
                    }
                }
            });
        }
    });
    (port, task)
}

async fn open_hub(backend: &DockerBackend, state: &Path) -> Arc<Hub> {
    Hub::open(
        Arc::new(backend.clone()),
        Store::new(state.to_path_buf()),
        Limits {
            memory_mb: 1024,
            ..Limits::default()
        },
        Arc::new(SystemClock::new()),
    )
    .await
    .expect("open hub")
}

async fn create_space(hub: &Arc<Hub>, name: &str) -> SpaceId {
    let (id, handle) = hub
        .create(name, Guest::Linux, None)
        .await
        .expect("create starts");
    handle.wait().await.expect("create finishes");
    id
}

async fn upload(client: &SpacesdClient, path: &str, bytes: &[u8]) {
    client
        .upload(
            path,
            bytes,
            UploadOptions {
                create_parents: true,
                run_as: Some("cua".to_string()),
                ..Default::default()
            },
        )
        .await
        .expect("upload guest file");
}

async fn probe(client: &SpacesdClient, targets: &[(&str, &str, u16)]) -> Value {
    let list: Vec<Value> = targets
        .iter()
        .map(|(key, host, port)| json!([key, host, port]))
        .collect();
    let arg = serde_json::to_string(&list).expect("probe json");
    let output = client
        .run(
            CuaCommand::new("python3")
                .arg("/home/cua/port_probe.py")
                .arg("probe")
                .arg(arg)
                .timeout(Duration::from_secs(15)),
        )
        .await
        .expect("run probe");
    assert!(
        output.success(),
        "probe failed: stdout={} stderr={}",
        output.stdout_str(),
        output.stderr_str()
    );
    serde_json::from_str(output.stdout_str().trim()).expect("probe answer")
}

async fn internet(client: &SpacesdClient) -> Value {
    let output = client
        .run(
            CuaCommand::new("python3")
                .arg("/home/cua/port_probe.py")
                .arg("internet")
                .timeout(Duration::from_secs(20)),
        )
        .await
        .expect("run internet probe");
    assert!(
        output.success(),
        "internet probe failed: {}",
        output.stderr_str()
    );
    serde_json::from_str(output.stdout_str().trim()).expect("internet answer")
}

fn is_reachable(value: &Value, key: &str, marker: &str) -> bool {
    value[key]["ok"].as_bool() == Some(true) && value[key]["body"].as_str() == Some(marker)
}

fn is_blocked(value: &Value, key: &str) -> bool {
    value[key]["connected"].as_bool() != Some(true)
}

async fn wait_both_names(
    client: &SpacesdClient,
    port: u16,
    marker: &str,
    timeout: Duration,
) -> Value {
    let deadline = Instant::now() + timeout;
    loop {
        let value = probe(
            client,
            &[
                ("docker", "host.docker.internal", port),
                ("localhost", "localhost", port),
            ],
        )
        .await;
        if is_reachable(&value, "docker", marker) && is_reachable(&value, "localhost", marker) {
            return value;
        }
        if Instant::now() >= deadline {
            return value;
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
}

async fn wait_guest_json(client: &SpacesdClient, path: &str, timeout: Duration) -> Value {
    let deadline = Instant::now() + timeout;
    loop {
        if let Ok(bytes) = client.download_vec(path).await
            && let Ok(value) = serde_json::from_slice::<Value>(&bytes)
        {
            return value;
        }
        assert!(
            Instant::now() < deadline,
            "guest file {path} did not appear"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs Docker and a private CUA_HOME"]
async fn live_port_preview_opens_one_port_and_closes_it_on_stop_pause_service_start() {
    setup::with_live(|env| async move {
        let temp = TempDir::new().expect("temp");
        let state = temp.path().join("state.json");
        let (port1, task1) = marker_server("P1").await;
        let (port2, task2) = marker_server("P2").await;
        let hub = open_hub(&env.backend, &state).await;
        let a = create_space(&hub, "Preview A").await;
        let b = create_space(&hub, "Preview B").await;

        let raw_a = env.backend.connect(a).await.expect("connect A");
        let raw_b = env.backend.connect(b).await.expect("connect B");
        for client in [&raw_a, &raw_b] {
            upload(client, "/home/cua/port_probe.py", PROBE_PY.as_bytes()).await;
        }
        upload(&raw_a, "/home/cua/port_hold.py", HOLD_PY.as_bytes()).await;

        // a. Before opening, A reaches neither listener by either name.
        let before = probe(
            &raw_a,
            &[
                ("docker_p1", "host.docker.internal", port1),
                ("local_p1", "localhost", port1),
                ("docker_p2", "host.docker.internal", port2),
                ("local_p2", "localhost", port2),
            ],
        )
        .await;
        for key in ["docker_p1", "local_p1", "docker_p2", "local_p2"] {
            assert!(is_blocked(&before, key), "a: {key} was not blocked: {before}");
        }

        // b. Open P1 for A: both names work, P2 stays blocked, B reaches nothing, internet works.
        assert_eq!(hub.open_port(a, port1).await, Ok(()));
        let reached = wait_both_names(&raw_a, port1, "P1", Duration::from_secs(10)).await;
        assert!(
            is_reachable(&reached, "docker", "P1"),
            "b: host.docker.internal:P1 failed: {reached}"
        );
        assert!(
            is_reachable(&reached, "localhost", "P1"),
            "b: localhost:P1 failed: {reached}"
        );
        let p2 = probe(
            &raw_a,
            &[
                ("docker", "host.docker.internal", port2),
                ("localhost", "localhost", port2),
            ],
        )
        .await;
        assert!(is_blocked(&p2, "docker"), "b: P2 via host.docker.internal: {p2}");
        assert!(is_blocked(&p2, "localhost"), "b: P2 via localhost: {p2}");
        let b_blocked = probe(
            &raw_b,
            &[
                ("docker_p1", "host.docker.internal", port1),
                ("local_p1", "localhost", port1),
                ("docker_p2", "host.docker.internal", port2),
                ("local_p2", "localhost", port2),
            ],
        )
        .await;
        for key in ["docker_p1", "local_p1", "docker_p2", "local_p2"] {
            assert!(is_blocked(&b_blocked, key), "b: B reached {key}: {b_blocked}");
        }
        let net = internet(&raw_a).await;
        assert_eq!(net["ok"], json!(true), "b: internet in A failed: {net}");

        // c. Hold a connection by each name, close the port, check new and held connections.
        let suffix = format!("{port1}");
        let ready_path = format!("/home/cua/held_ready_{suffix}.json");
        let go_path = format!("/home/cua/held_go_{suffix}.json");
        let result_path = format!("/home/cua/held_result_{suffix}.json");
        let handle = raw_a
            .spawn(
                CuaCommand::new("python3")
                    .arg("-u")
                    .arg("/home/cua/port_hold.py")
                    .arg(port1.to_string())
                    .arg(&ready_path)
                    .arg(&go_path)
                    .arg(&result_path)
                    .arg("P1"),
            )
            .await
            .expect("spawn hold script");
        drop(handle);
        let ready = wait_guest_json(&raw_a, &ready_path, Duration::from_secs(10)).await;
        assert_eq!(
            ready["host.docker.internal"]["ok"],
            json!(true),
            "c: held host.docker.internal connection did not get P1: {ready}"
        );
        assert_eq!(
            ready["localhost"]["ok"],
            json!(true),
            "c: held localhost connection did not get P1: {ready}"
        );
        assert_eq!(hub.close_port(a).await, Ok(()));
        let closed = probe(
            &raw_a,
            &[
                ("docker", "host.docker.internal", port1),
                ("localhost", "localhost", port1),
            ],
        )
        .await;
        assert!(is_blocked(&closed, "docker"), "c: new connection worked: {closed}");
        assert!(is_blocked(&closed, "localhost"), "c: new localhost connection worked: {closed}");
        upload(&raw_a, &go_path, b"go").await;
        let held = wait_guest_json(&raw_a, &result_path, Duration::from_secs(10)).await;
        let still_works = held["host.docker.internal"]["received"] == json!(true)
            || held["localhost"]["received"] == json!(true);
        if still_works {
            panic!(
                "c: a held connection carried data after the port was closed; new connections: {closed}; held: {held}"
            );
        }

        // d. Open, pause, resume: works again by both names.
        assert_eq!(hub.open_port(a, port1).await, Ok(()));
        let before_pause = wait_both_names(&raw_a, port1, "P1", Duration::from_secs(10)).await;
        assert!(
            is_reachable(&before_pause, "docker", "P1")
                && is_reachable(&before_pause, "localhost", "P1"),
            "d: before pause: {before_pause}"
        );
        hub.pause(a, false).await.expect("pause starts").wait().await.expect("pause done");
        hub.start(a).await.expect("start starts").wait().await.expect("start done");
        let raw_a = env.backend.connect(a).await.expect("connect A after resume");
        let after = wait_both_names(&raw_a, port1, "P1", Duration::from_secs(15)).await;
        let docker_ok = is_reachable(&after, "docker", "P1");
        let local_ok = is_reachable(&after, "localhost", "P1");
        if !docker_ok || !local_ok {
            let mut missing = Vec::new();
            if !docker_ok {
                missing.push("host.docker.internal");
            }
            if !local_ok {
                missing.push("localhost");
            }
            panic!("d: after pause and resume P1 does not work by: {}; answer: {after}", missing.join(", "));
        }

        // e. Open, stop, start: closed.
        assert_eq!(hub.open_port(a, port1).await, Ok(()));
        let before_stop = wait_both_names(&raw_a, port1, "P1", Duration::from_secs(10)).await;
        assert!(
            is_reachable(&before_stop, "docker", "P1")
                && is_reachable(&before_stop, "localhost", "P1"),
            "e: before stop: {before_stop}"
        );
        hub.stop(a).await.expect("stop starts").wait().await.expect("stop done");
        hub.start(a).await.expect("start starts").wait().await.expect("start done");
        let raw_a = env.backend.connect(a).await.expect("connect A after stop/start");
        let after_stop = probe(
            &raw_a,
            &[
                ("docker", "host.docker.internal", port1),
                ("localhost", "localhost", port1),
            ],
        )
        .await;
        assert!(is_blocked(&after_stop, "docker"), "e: P1 still works by host.docker.internal: {after_stop}");
        assert!(is_blocked(&after_stop, "localhost"), "e: P1 still works by localhost: {after_stop}");

        // f. Open, drop the service without its close, open a new hub on the same folder.
        assert_eq!(hub.open_port(a, port1).await, Ok(()));
        let before_drop = wait_both_names(&raw_a, port1, "P1", Duration::from_secs(10)).await;
        assert!(
            is_reachable(&before_drop, "docker", "P1")
                && is_reachable(&before_drop, "localhost", "P1"),
            "f: before drop: {before_drop}"
        );
        drop(hub);
        let restarted = open_hub(&env.backend, &state).await;
        let raw_a = env.backend.connect(a).await.expect("connect A after new hub");
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let value = probe(
                &raw_a,
                &[
                    ("docker", "host.docker.internal", port1),
                    ("localhost", "localhost", port1),
                ],
            )
            .await;
            let open_now = value["docker"]["connected"] == json!(true)
                || value["localhost"]["connected"] == json!(true);
            if !open_now {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "f: P1 still open after new hub first list: {value}"
            );
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        drop(restarted);
        drop(raw_a);
        drop(raw_b);
        task1.abort();
        task2.abort();
    })
    .await;
}
