use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;
use tempfile::TempDir;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub struct TestEnv {
    pub _temp: TempDir,
    pub root: PathBuf,
    pub home: PathBuf,
    pub data: PathBuf,
    pub bin: PathBuf,
    pub cwd: PathBuf,
    pub path: String,
    pub docker_host: String,
}

impl TestEnv {
    pub fn new() -> Self {
        Self::new_in("root")
    }

    pub fn new_in(name: &str) -> Self {
        let temp = TempDir::new().expect("temp dir");
        let root = temp.path().join(name);
        let home = root.join("home");
        let data = home
            .join("Library")
            .join("Application Support")
            .join("pasokon");
        let bin = root.join("bin");
        let cwd = root.join("cwd");
        for dir in [&home, &bin, &cwd] {
            fs::create_dir_all(dir).expect("create test folder");
        }
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).expect("bin mode");
        let path = bin.to_string_lossy().into_owned();
        let docker_host = format!("unix://{}", root.join("missing-docker.sock").display());
        Self {
            root,
            _temp: temp,
            home,
            data,
            bin,
            cwd,
            path,
            docker_host,
        }
    }

    pub fn link_current_exe(&self) {
        let target = Path::new(env!("CARGO_BIN_EXE_pasokon"));
        let link = self.bin.join("pasokon");
        let _ = fs::remove_file(&link);
        std::os::unix::fs::symlink(target, link).expect("link pasokon");
    }

    pub fn make_executable(&self, path: &Path, content: &str) -> PathBuf {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("parent");
        }
        fs::write(path, content).expect("write executable");
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("exe mode");
        path.to_path_buf()
    }

    pub fn write_info(&self, port: u16, pid: u32, version: &str, token: &str) {
        fs::create_dir_all(&self.data).expect("data dir");
        fs::set_permissions(&self.data, fs::Permissions::from_mode(0o700)).expect("data mode");
        let path = self.data.join("daemon.json");
        let text = serde_json::json!({
            "port": port,
            "pid": pid,
            "version": version,
            "protocol": 1,
            "token": token,
        })
        .to_string();
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&path)
            .expect("open daemon.json");
        file.set_permissions(fs::Permissions::from_mode(0o600))
            .expect("daemon.json mode");
        file.write_all(text.as_bytes()).expect("write daemon.json");
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_pasokon"));
        command
            .env_clear()
            .env("HOME", &self.home)
            .env("PATH", &self.path)
            .env("DOCKER_HOST", &self.docker_host)
            .current_dir(&self.cwd)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    pub fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().expect("run pasokon")
    }

    pub fn run_within(&self, args: &[&str], limit: Duration) -> Output {
        let mut child = self.command(args).spawn().expect("spawn pasokon");
        let started = Instant::now();
        loop {
            if child.try_wait().expect("try_wait").is_some() {
                return child.wait_with_output().expect("collect pasokon");
            }
            if started.elapsed() > limit {
                let _ = child.kill();
                let _ = child.wait();
                panic!("pasokon did not end within {limit:?}");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

pub fn stdout_text(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).expect("stdout utf8")
}

pub fn stderr_text(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).expect("stderr utf8")
}

pub fn json_output(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).expect("doctor JSON")
}

pub fn check<'a>(value: &'a Value, id: &str) -> &'a Value {
    value["checks"]
        .as_array()
        .expect("checks array")
        .iter()
        .find(|item| item["id"] == id)
        .unwrap_or_else(|| panic!("missing check {id}: {value}"))
}

pub fn ids(value: &Value) -> Vec<String> {
    value["checks"]
        .as_array()
        .expect("checks array")
        .iter()
        .map(|item| item["id"].as_str().expect("id").to_string())
        .collect()
}
