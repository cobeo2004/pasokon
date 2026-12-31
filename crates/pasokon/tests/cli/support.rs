#![allow(dead_code)]
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use tempfile::TempDir;

use super::daemon_file::{data_dir, write_harness_info, write_info};
use super::harness::Harness;

pub struct Env {
    pub temp: TempDir,
    pub home: PathBuf,
    pub cwd: PathBuf,
    pub data: PathBuf,
}

impl Env {
    pub fn new() -> Self {
        let temp = TempDir::new().expect("temp dir");
        let home = temp.path().join("home");
        let cwd = temp.path().join("cwd");
        std::fs::create_dir_all(&home).expect("home");
        std::fs::create_dir_all(&cwd).expect("cwd");
        let cwd = std::fs::canonicalize(&cwd).expect("canonical cwd");
        let data = data_dir(&home);
        Self {
            temp,
            home,
            cwd,
            data,
        }
    }

    pub fn cwd_string(&self) -> String {
        self.cwd.to_string_lossy().into_owned()
    }

    pub fn write_info(&self, port: u16, pid: u32, token: &str) {
        write_info(&self.data, port, pid, token);
    }

    pub fn write_harness(&self, harness: &Harness) {
        write_harness_info(harness, &self.data);
    }

    pub fn run(&self, args: &[&str], envs: &[(&str, &str)], stdin: Option<&[u8]>) -> Output {
        run_raw(&self.home, &self.cwd, envs, args, stdin)
    }

    pub fn spawn(&self, args: &[&str], envs: &[(&str, &str)]) -> std::process::Child {
        let mut command = Command::new(env!("CARGO_BIN_EXE_pasokon"));
        command
            .env_clear()
            .env("HOME", &self.home)
            .current_dir(&self.cwd)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (name, value) in envs {
            command.env(name, value);
        }
        command.spawn().expect("spawn pasokon")
    }
}

pub fn run_raw(
    home: &Path,
    cwd: &Path,
    envs: &[(&str, &str)],
    args: &[&str],
    stdin: Option<&[u8]>,
) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_pasokon"));
    command
        .env_clear()
        .env("HOME", home)
        .current_dir(cwd)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (name, value) in envs {
        command.env(name, value);
    }
    if stdin.is_some() {
        command.stdin(Stdio::piped());
    } else {
        command.stdin(Stdio::null());
    }
    let mut child = command.spawn().expect("spawn pasokon");
    if let Some(bytes) = stdin
        && let Some(mut handle) = child.stdin.take()
    {
        let _ = handle.write_all(bytes);
    }
    child.wait_with_output().expect("wait pasokon")
}

pub fn stdout_text(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).expect("stdout utf8")
}

pub fn stderr_text(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).expect("stderr utf8")
}

pub fn error_envelope(code: &str, message: &str) -> serde_json::Value {
    serde_json::json!({"error": {"code": code, "message": message}})
}

pub fn parse_stdout_json(output: &Output) -> serde_json::Value {
    serde_json::from_slice(&output.stdout).expect("stdout JSON")
}
