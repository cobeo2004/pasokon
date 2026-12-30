use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use pasokon_core::{SpaceId, State};
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::http;
use crate::process_support::{self, Daemon};

const READY_TIMEOUT: Duration = Duration::from_secs(30);
const EXIT_TIMEOUT: Duration = Duration::from_secs(45);
const CREATE_TIMEOUT: Duration = Duration::from_secs(240);
const LINE: &str = "{\"protocol\":1,\"settings\":{\"memoryMb\":1024}}";

struct Cleanup {
    daemon: Option<Daemon>,
    tag: String,
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        drop(self.daemon.take());
        cleanup_tag(&self.tag);
    }
}

fn docker_failure(args: &[&str], stderr: &str) {
    let message = format!("docker {} failed: {stderr}", args.join(" "));
    if std::thread::panicking() {
        eprintln!("{message}");
    } else {
        panic!("{message}");
    }
}

fn docker_output(args: &[&str]) -> String {
    let output = match Command::new("docker").args(args).output() {
        Ok(output) => output,
        Err(error) => {
            docker_failure(args, &error.to_string());
            return String::new();
        }
    };
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        docker_failure(args, &stderr);
        return String::new();
    }
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn cleanup_tag(tag: &str) {
    let filter = format!("label=ai.cua.home={tag}");
    let containers = docker_output(&["ps", "-aq", "--filter", &filter]);
    for id in containers.lines().filter(|line| !line.is_empty()) {
        let name = docker_output(&["inspect", "-f", "{{.Name}}", id]);
        if name == "/cua-runsc-helper" {
            continue;
        }
        let _ = docker_output(&["rm", "-f", "-v", id]);
    }
    let networks = docker_output(&["network", "ls", "-q", "--filter", &filter]);
    for id in networks.lines().filter(|line| !line.is_empty()) {
        let _ = docker_output(&["network", "rm", id]);
    }
    let volumes = docker_output(&["volume", "ls", "-q", "--filter", &filter]);
    for id in volumes.lines().filter(|line| !line.is_empty()) {
        let _ = docker_output(&["volume", "rm", id]);
    }
}

struct Live {
    data_dir: PathBuf,
    home: PathBuf,
    user_home: String,
    docker_host: Option<String>,
    cleanup: Cleanup,
    _temp: TempDir,
}

impl Live {
    fn new() -> Self {
        let temp = TempDir::new().expect("temp dir");
        let data_dir = temp.path().join("Application Support").join("pasokon");
        let home = temp.path().join("home");
        std::fs::create_dir_all(&home).expect("make home");
        let user_home = std::env::var("HOME").expect("HOME must be set for live Docker tests");
        let tag = cua_vmm::container::home_tag_for(&data_dir.join("cua"));
        Self {
            data_dir,
            home,
            user_home,
            docker_host: std::env::var("DOCKER_HOST").ok(),
            cleanup: Cleanup { daemon: None, tag },
            _temp: temp,
        }
    }

    fn start(&mut self) -> (u16, String) {
        let mut daemon = process_support::spawn_at(
            &self.data_dir,
            &self.home,
            self.docker_host.as_deref(),
            &[("HOME", self.user_home.as_str())],
        );
        daemon.send_line(LINE);
        let line = daemon.read_line(READY_TIMEOUT);
        let ready: Value = serde_json::from_str(&line).expect("ready JSON");
        assert_eq!(ready["ready"], true, "line: {line}");
        let port = ready["port"].as_u64().expect("port") as u16;
        let token = ready["operatorToken"]
            .as_str()
            .expect("operator token")
            .to_string();
        self.cleanup.daemon = Some(daemon);
        (port, token)
    }

    fn stop(&mut self) {
        let mut daemon = self.cleanup.daemon.take().expect("daemon running");
        daemon.close_stdin();
        let outcome = daemon.finish(EXIT_TIMEOUT);
        assert_eq!(outcome.code, Some(0), "stderr: {}", outcome.stderr);
    }
}

fn snapshot(port: u16, token: &str) -> Value {
    let response = http::sync_request(
        port,
        "GET",
        "/v1/operator/snapshot",
        &http::headers(port, token),
        b"",
    );
    assert_eq!(response.status, 200, "body: {}", response.text());
    response.json()
}

fn space_in(snapshot: &Value, id: SpaceId) -> Option<Value> {
    snapshot["snapshot"]["spaces"]
        .as_array()
        .and_then(|spaces| {
            spaces
                .iter()
                .find(|space| space["id"].as_str() == Some(&id.to_string()))
                .cloned()
        })
}

fn create(port: u16, token: &str, name: &str) -> SpaceId {
    let body = json!({"name": name, "workspace": null}).to_string();
    let response = http::sync_request(
        port,
        "POST",
        "/v1/operator/spaces",
        &http::headers(port, token),
        body.as_bytes(),
    );
    assert_eq!(response.status, 200, "body: {}", response.text());
    let value = response.json();
    SpaceId::parse(value["spaceId"].as_str().expect("spaceId")).expect("space id")
}

fn wait_running(port: u16, token: &str, id: SpaceId) {
    let deadline = Instant::now() + CREATE_TIMEOUT;
    loop {
        let snap = snapshot(port, token);
        if let Some(space) = space_in(&snap, id)
            && space["status"]["kind"] == "running"
        {
            return;
        }
        if let Some(space) = space_in(&snap, id)
            && space["status"]["kind"] == "failed"
        {
            panic!("create failed: {space}");
        }
        assert!(Instant::now() < deadline, "create did not finish in time");
        std::thread::sleep(Duration::from_millis(500));
    }
}

fn container_running(id: SpaceId) -> bool {
    let name = format!("pasokon-{id}");
    let args = ["inspect", "-f", "{{.State.Running}}", &name];
    let output = match Command::new("docker").args(args).output() {
        Ok(output) => output,
        Err(error) => {
            docker_failure(&args, &error.to_string());
            return false;
        }
    };
    if output.status.success() {
        return String::from_utf8_lossy(&output.stdout).trim() == "true";
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    if stderr.to_ascii_lowercase().contains("no such") {
        return false;
    }
    docker_failure(&args, stderr.trim());
    false
}

fn container_exists(id: SpaceId) -> bool {
    let name = format!("pasokon-{id}");
    let filter = format!("name=^/{name}$");
    let listed = docker_output(&["ps", "-aq", "--filter", &filter]);
    !listed.is_empty()
}

fn wait_container_gone(id: SpaceId) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while container_exists(id) {
        assert!(Instant::now() < deadline, "container was not deleted");
        std::thread::sleep(Duration::from_millis(250));
    }
}

fn delete(port: u16, token: &str, id: SpaceId) {
    let body = r#"{"op":"delete"}"#;
    let response = http::sync_request(
        port,
        "POST",
        &format!("/v1/operator/spaces/{id}/run"),
        &http::headers(port, token),
        body.as_bytes(),
    );
    assert_eq!(response.status, 200, "body: {}", response.text());
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let snap = snapshot(port, token);
        if space_in(&snap, id).is_none() {
            break;
        }
        assert!(Instant::now() < deadline, "delete did not finish in time");
        std::thread::sleep(Duration::from_millis(250));
    }
    wait_container_gone(id);
}

#[test]
#[ignore = "needs Docker"]
fn daemon_live_create_survives_close_reattaches_and_cancels_create() {
    let mut live = Live::new();
    let (port, token) = live.start();
    let id = create(port, &token, "Live Desk");
    wait_running(port, &token, id);
    assert!(container_running(id));

    live.stop();
    assert!(
        container_running(id),
        "closing the daemon must leave the desktop running"
    );

    let (port, token) = live.start();
    let snap = snapshot(port, &token);
    let attached = space_in(&snap, id).expect("space is attached again");
    assert_eq!(attached["status"]["kind"], "running", "space: {attached}");

    delete(port, &token, id);
    assert!(!container_exists(id));
    live.stop();

    let (port, token) = live.start();
    let cancelled = create(port, &token, "Cancel Me");
    live.stop();
    assert!(
        !container_exists(cancelled),
        "closing during a create must leave no container"
    );
    let state_text =
        std::fs::read_to_string(live.data_dir.join("state.json")).expect("state file exists");
    let state = State::load(&state_text).expect("state loads");
    assert!(
        state.spaces.is_empty(),
        "cancelled create must leave no saved space: {:?}",
        state.spaces.keys().collect::<Vec<_>>()
    );
}
