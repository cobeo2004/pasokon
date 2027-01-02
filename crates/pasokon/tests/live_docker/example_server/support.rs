//! Compose, files and Docker helpers for the example server live test.

use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use tempfile::TempDir;
use tokio::process::Command;

const TIMEOUT: Duration = Duration::from_secs(300);

pub fn example_compose() -> PathBuf {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/remote-docker-server/compose.yaml");
    std::fs::canonicalize(path).expect("example compose.yaml")
}

pub fn fixture_compose() -> PathBuf {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/example-server/compose.test.yaml");
    std::fs::canonicalize(path).expect("fixture compose.test.yaml")
}

pub fn random_hex(bytes: usize) -> String {
    use std::io::Read as _;
    let mut data = vec![0u8; bytes];
    std::fs::File::open("/dev/urandom")
        .expect("open /dev/urandom")
        .read_exact(&mut data)
        .expect("read /dev/urandom");
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut text = String::with_capacity(bytes * 2);
    for byte in data {
        text.push(HEX[(byte >> 4) as usize] as char);
        text.push(HEX[(byte & 0x0f) as usize] as char);
    }
    text
}

pub fn compose_command(files: &[&Path], project: Option<&str>, env_file: &Path) -> Command {
    let mut cmd = Command::new("docker");
    cmd.arg("compose").arg("--env-file").arg(env_file);
    if let Some(project) = project {
        cmd.arg("-p").arg(project);
    }
    for file in files {
        cmd.arg("-f").arg(file);
    }
    cmd.env_remove("DOMAIN")
        .env_remove("CUA_ENV_TOKEN")
        .env_remove("DESKTOP_MEMORY")
        .env_remove("COMPOSE_PROJECT_NAME")
        .env_remove("COMPOSE_FILE")
        .env_remove("COMPOSE_PROFILES")
        .env_remove("COMPOSE_ENV_FILES")
        .stdin(Stdio::null())
        .kill_on_drop(true);
    cmd
}

pub async fn run_command(mut cmd: Command, label: &str) -> Output {
    match tokio::time::timeout(TIMEOUT, cmd.output()).await {
        Ok(Ok(output)) => output,
        Ok(Err(error)) => panic!("{label}: {error}"),
        Err(_) => panic!("{label} timed out"),
    }
}

pub fn output_text(output: &Output) -> String {
    format!(
        "status {:?}\nstdout:\n{}\nstderr:\n{}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

pub struct Server {
    project: String,
    domain: String,
    token: String,
    temp: TempDir,
    example: PathBuf,
    fixture: PathBuf,
    env_file: PathBuf,
    fired: AtomicBool,
}

impl Server {
    pub fn new() -> Self {
        let temp = TempDir::new().expect("temp dir");
        let env_file = temp.path().join("empty.env");
        std::fs::write(&env_file, "").expect("write empty env file");
        Self {
            project: format!("pasokon-example-{}", random_hex(4)),
            domain: "computer.example.com".to_string(),
            token: random_hex(32),
            temp,
            example: example_compose(),
            fixture: fixture_compose(),
            env_file,
            fired: AtomicBool::new(false),
        }
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    pub fn project(&self) -> &str {
        &self.project
    }

    pub fn example(&self) -> &Path {
        &self.example
    }

    pub fn fixture(&self) -> &Path {
        &self.fixture
    }

    pub fn env_file(&self) -> &Path {
        &self.env_file
    }

    pub fn temp_path(&self, name: &str) -> PathBuf {
        self.temp.path().join(name)
    }

    pub fn compose(&self, args: &[&str]) -> Command {
        let mut cmd = compose_command(
            &[&self.example, &self.fixture],
            Some(&self.project),
            &self.env_file,
        );
        cmd.env("DOMAIN", &self.domain)
            .env("CUA_ENV_TOKEN", &self.token)
            .env("DESKTOP_MEMORY", "2g")
            .args(args);
        cmd
    }

    pub async fn run(&self, args: &[&str], label: &str) -> Output {
        run_command(self.compose(args), label).await
    }

    pub async fn caddy_port(&self, container_port: u16) -> u16 {
        let port = container_port.to_string();
        let output = self.run(&["port", "caddy", &port], "compose port").await;
        assert!(
            output.status.success(),
            "compose port failed: {}",
            output_text(&output)
        );
        let text = String::from_utf8_lossy(&output.stdout);
        let line = text.lines().next().unwrap_or("").trim();
        line.rsplit_once(':')
            .and_then(|(_, port)| port.parse::<u16>().ok())
            .unwrap_or_else(|| panic!("unexpected compose port output: {text:?}"))
    }

    pub async fn cleanup_and_verify(&self) -> Result<(), String> {
        let down = self
            .run(&["down", "-v", "--remove-orphans"], "compose down -v")
            .await;
        if !down.status.success() {
            return Err(format!(
                "docker compose down -v failed: {}",
                output_text(&down)
            ));
        }
        self.fired.store(true, Ordering::SeqCst);
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let leftovers = self.leftovers().await?;
            if leftovers.is_empty() {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(format!(
                    "resources left after down -v: {}",
                    leftovers.join(", ")
                ));
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    async fn leftovers(&self) -> Result<Vec<String>, String> {
        let label = format!("label=com.docker.compose.project={}", self.project);
        let mut left = Vec::new();
        for (kind, args) in [
            ("container", vec!["ps", "-a", "--format", "{{.Names}}"]),
            ("network", vec!["network", "ls", "--format", "{{.Name}}"]),
            ("volume", vec!["volume", "ls", "--format", "{{.Name}}"]),
        ] {
            let mut cmd = Command::new("docker");
            cmd.args(args)
                .arg("--filter")
                .arg(&label)
                .stdin(Stdio::null())
                .kill_on_drop(true);
            let output = run_command(cmd, "docker leftovers").await;
            if !output.status.success() {
                return Err(format!(
                    "docker {kind} list failed: {}",
                    output_text(&output)
                ));
            }
            for line in String::from_utf8_lossy(&output.stdout).lines() {
                let name = line.trim();
                if !name.is_empty() {
                    left.push(format!("{kind} {name}"));
                }
            }
        }
        Ok(left)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        if self.fired.swap(true, Ordering::SeqCst) {
            return;
        }
        let _ = std::process::Command::new("docker")
            .arg("compose")
            .arg("--env-file")
            .arg(&self.env_file)
            .arg("-p")
            .arg(&self.project)
            .arg("-f")
            .arg(&self.example)
            .arg("-f")
            .arg(&self.fixture)
            .args(["down", "-v", "--remove-orphans"])
            .env("DOMAIN", &self.domain)
            .env("CUA_ENV_TOKEN", &self.token)
            .env("DESKTOP_MEMORY", "2g")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

pub async fn curl_status(url: &str, cacert: Option<&Path>) -> u16 {
    let mut cmd = Command::new("curl");
    cmd.args(["-sS", "-o", "/dev/null", "-w", "%{http_code}"]);
    if let Some(cacert) = cacert {
        cmd.arg("--cacert").arg(cacert);
    }
    cmd.arg(url).stdin(Stdio::null()).kill_on_drop(true);
    let output = run_command(cmd, "curl").await;
    assert!(
        output.status.success(),
        "curl {url} failed: {}",
        output_text(&output)
    );
    let text = String::from_utf8_lossy(&output.stdout);
    text.trim()
        .parse::<u16>()
        .unwrap_or_else(|_| panic!("curl status {text:?} for {url}"))
}

pub async fn curl_config_status(config: &Path) -> u16 {
    let mut cmd = Command::new("curl");
    cmd.arg("--config")
        .arg(config)
        .stdin(Stdio::null())
        .kill_on_drop(true);
    let output = run_command(cmd, "curl token call").await;
    assert!(
        output.status.success(),
        "curl token call failed with status {:?}",
        output.status.code()
    );
    let text = String::from_utf8_lossy(&output.stdout);
    text.trim()
        .parse::<u16>()
        .unwrap_or_else(|_| panic!("unexpected curl config status: {text:?}"))
}
