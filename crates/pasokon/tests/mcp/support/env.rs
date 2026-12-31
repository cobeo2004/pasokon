use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use tempfile::TempDir;

use crate::daemon_file;
use crate::harness::Harness;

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
        let data = daemon_file::data_dir(&home);
        Self {
            temp,
            home,
            cwd,
            data,
        }
    }

    pub fn write_info(&self, port: u16, pid: u32, token: &str) {
        daemon_file::write_info(&self.data, port, pid, token);
    }

    pub fn write_harness(&self, harness: &Harness) {
        daemon_file::write_harness_info(harness, &self.data);
    }

    pub fn run(&self, args: &[&str], envs: &[(&str, &str)], stdin: Option<&[u8]>) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_pasokon"));
        command
            .env_clear()
            .env("HOME", &self.home)
            .current_dir(&self.cwd)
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
}
