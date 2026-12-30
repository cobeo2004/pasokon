#![allow(dead_code)]
use std::io::{BufRead, BufReader, Write};
use std::os::unix::process::ExitStatusExt;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tempfile::TempDir;

#[path = "slots.rs"]
mod slots;
use slots::{SlotGuard, acquire_slot};

pub const VALID_LINE: &str = "{\"protocol\":1,\"settings\":{}}";
pub struct Dirs {
    pub temp: TempDir,
    pub data_dir: PathBuf,
    pub home: PathBuf,
    pub docker_host: String,
}

pub fn dirs() -> Dirs {
    let temp = TempDir::new().expect("temp dir");
    let data_dir = temp.path().join("data dir");
    let home = temp.path().join("home");
    std::fs::create_dir_all(&home).expect("make home");
    let docker_host = format!(
        "unix://{}",
        temp.path().join("missing-docker.sock").display()
    );
    Dirs {
        temp,
        data_dir,
        home,
        docker_host,
    }
}

pub struct Outcome {
    pub code: Option<i32>,
    pub signal: Option<i32>,
    pub extra_stdout: Vec<String>,
    pub stderr: String,
}

pub struct Daemon {
    child: Child,
    pub pid: u32,
    stdin: Option<ChildStdin>,
    stdout_rx: Receiver<String>,
    stdout_thread: Option<JoinHandle<()>>,
    stderr_text: Arc<Mutex<String>>,
    stderr_thread: Option<JoinHandle<()>>,
    _slot: SlotGuard,
}

pub fn spawn_at(
    data_dir: &std::path::Path,
    home: &std::path::Path,
    docker_host: Option<&str>,
    extra_env: &[(&str, &str)],
) -> Daemon {
    let slot = acquire_slot();
    let mut command = Command::new(env!("CARGO_BIN_EXE_pasokon"));
    command
        .arg("daemon")
        .arg("--stdio-parent")
        .arg("--data-dir")
        .arg(data_dir)
        .env("HOME", home)
        .env_remove("DOCKER_HOST")
        .env_remove("PASOKON_DAEMON_ENV")
        .env_remove("DO_NOT_TRACK")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (name, _) in std::env::vars_os() {
        if name.as_encoded_bytes().starts_with(b"CUA_") {
            command.env_remove(name);
        }
    }
    if let Some(docker_host) = docker_host {
        command.env("DOCKER_HOST", docker_host);
    }
    for (name, value) in extra_env {
        command.env(name, value);
    }
    let mut child = command.spawn().expect("spawn pasokon");
    let pid = child.id();
    let stdin = child.stdin.take();
    let stdout = child.stdout.take().expect("stdout");
    let stderr = child.stderr.take().expect("stderr");
    let (tx, stdout_rx) = std::sync::mpsc::channel();
    let stdout_thread = std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            match line {
                Ok(line) => {
                    if tx.send(line).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });
    let stderr_text = Arc::new(Mutex::new(String::new()));
    let stderr_clone = Arc::clone(&stderr_text);
    let stderr_thread = std::thread::spawn(move || {
        for line in BufReader::new(stderr).lines() {
            match line {
                Ok(line) => {
                    if let Ok(mut text) = stderr_clone.lock() {
                        text.push_str(&line);
                        text.push('\n');
                    }
                }
                Err(_) => break,
            }
        }
    });
    Daemon {
        child,
        pid,
        stdin,
        stdout_rx,
        stdout_thread: Some(stdout_thread),
        stderr_text,
        stderr_thread: Some(stderr_thread),
        _slot: slot,
    }
}

impl Daemon {
    pub fn spawn(dirs: &Dirs, extra_env: &[(&str, &str)], docker_host: &str) -> Self {
        spawn_at(&dirs.data_dir, &dirs.home, Some(docker_host), extra_env)
    }

    pub fn send_line(&mut self, line: &str) {
        let stdin = self.stdin.as_mut().expect("stdin open");
        stdin.write_all(line.as_bytes()).expect("write line");
        stdin.write_all(b"\n").expect("write newline");
        stdin.flush().expect("flush line");
    }

    pub fn send_raw(&mut self, text: &str) {
        let stdin = self.stdin.as_mut().expect("stdin open");
        stdin.write_all(text.as_bytes()).expect("write raw");
        stdin.flush().expect("flush raw");
    }

    pub fn close_stdin(&mut self) {
        drop(self.stdin.take());
    }

    pub fn signal(&self, name: &str) {
        let status = Command::new("kill")
            .arg(format!("-{name}"))
            .arg(self.pid.to_string())
            .status()
            .expect("run kill");
        assert!(status.success(), "kill -{name} failed");
    }

    pub fn read_line(&mut self, timeout: Duration) -> String {
        match self.stdout_rx.recv_timeout(timeout) {
            Ok(line) => line,
            Err(error) => {
                let stderr = self.stderr_so_far();
                panic!("no stdout line within {timeout:?}: {error}; stderr: {stderr}");
            }
        }
    }

    pub fn wait_exit(&mut self, timeout: Duration) -> ExitStatus {
        let deadline = Instant::now() + timeout;
        loop {
            match self.child.try_wait().expect("try_wait") {
                Some(status) => return status,
                None => {
                    if Instant::now() >= deadline {
                        let stderr = self.stderr_so_far();
                        let _ = self.child.kill();
                        let _ = self.child.wait();
                        panic!("daemon did not exit within {timeout:?}; stderr: {stderr}");
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
        }
    }

    pub fn stderr_so_far(&self) -> String {
        match self.stderr_text.lock() {
            Ok(text) => text.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    pub fn finish(mut self, timeout: Duration) -> Outcome {
        let status = self.wait_exit(timeout);
        if let Some(thread) = self.stdout_thread.take() {
            let _ = thread.join();
        }
        if let Some(thread) = self.stderr_thread.take() {
            let _ = thread.join();
        }
        let mut extra_stdout = Vec::new();
        while let Ok(line) = self.stdout_rx.try_recv() {
            extra_stdout.push(line);
        }
        let stderr = match self.stderr_text.lock() {
            Ok(text) => text.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        };
        let code = status.code();
        let signal = status.signal();
        Outcome {
            code,
            signal,
            extra_stdout,
            stderr,
        }
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        if let Ok(None) = self.child.try_wait() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        if let Some(thread) = self.stdout_thread.take() {
            let _ = thread.join();
        }
        if let Some(thread) = self.stderr_thread.take() {
            let _ = thread.join();
        }
    }
}

pub fn read_json(line: &str) -> serde_json::Value {
    serde_json::from_str(line).expect("JSON line")
}
