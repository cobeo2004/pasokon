//! Who listens on a port of this Mac.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use pasokon_core::project::blocked_program;
use pasokon_core::{CoreError, ErrorCode};
use tokio::io::AsyncReadExt;
use tokio::net::TcpStream;
use tokio::process::{Child, Command};

const OUTPUT_CAP: usize = 64 * 1024;
const PROBE_LIMIT: Duration = Duration::from_millis(300);
const DEFAULT_LIMIT: Duration = Duration::from_secs(3);
const CHECK_FAILED: &str = "The port could not be checked.";
const SYSTEM_USES: &str = "A system service uses this port, so it can't be opened.";
const PROTECTED_USES: &str =
    "Orca, Docker or another protected program uses this port, so it can't be opened.";

/// The two Mac tools that say who listens on a port, always run by absolute path.
#[derive(Clone)]
pub struct HostPorts {
    lsof: PathBuf,
    ps: PathBuf,
    limit: Duration,
}

impl Default for HostPorts {
    fn default() -> Self {
        Self {
            lsof: PathBuf::from("/usr/sbin/lsof"),
            ps: PathBuf::from("/bin/ps"),
            limit: DEFAULT_LIMIT,
        }
    }
}

#[cfg(feature = "testing")]
impl HostPorts {
    /// Builds a check with its own tool paths and limit.
    pub fn with_limit(lsof: PathBuf, ps: PathBuf, limit: Duration) -> Self {
        Self { lsof, ps, limit }
    }

    /// Builds a check whose tools do not exist.
    pub fn missing() -> Self {
        Self::with_limit(
            PathBuf::from("/dev/null/pasokon-lsof"),
            PathBuf::from("/dev/null/pasokon-ps"),
            DEFAULT_LIMIT,
        )
    }
}

impl HostPorts {
    /// Checks that no protected program or service listens on this port.
    pub async fn check(&self, port: u16) -> Result<(), CoreError> {
        let limit = self.limit;
        match tokio::time::timeout(limit, self.check_inner(port)).await {
            Ok(result) => result,
            Err(_) => Err(check_failed()),
        }
    }

    async fn check_inner(&self, port: u16) -> Result<(), CoreError> {
        let pids = self.listeners(port).await?;
        if pids.is_empty() {
            return probe(port).await;
        }
        let joined = pids
            .iter()
            .map(u32::to_string)
            .collect::<Vec<String>>()
            .join(",");
        let (code, bytes) = run_tool(&self.ps, &["-o", "pid=,comm=", "-p", &joined]).await?;
        if code != Some(0) {
            return Err(check_failed());
        }
        let paths = parse_ps(&bytes, &pids)?;
        if paths.iter().any(|path| blocked_program(path)) {
            Err(protected_uses())
        } else {
            Ok(())
        }
    }

    async fn listeners(&self, port: u16) -> Result<Vec<u32>, CoreError> {
        let filter = format!("-iTCP:{port}");
        let (code, bytes) = run_tool(&self.lsof, &["-nP", &filter, "-sTCP:LISTEN", "-Fp"]).await?;
        if bytes.is_empty() && matches!(code, Some(0) | Some(1)) {
            return Ok(Vec::new());
        }
        if code != Some(0) {
            return Err(check_failed());
        }
        parse_lsof(&bytes)
    }
}

async fn run_tool(program: &PathBuf, args: &[&str]) -> Result<(Option<i32>, Vec<u8>), CoreError> {
    let mut command = Command::new(program);
    command
        .args(args)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let mut child = command.spawn().map_err(|_| check_failed())?;
    let Some(mut stdout) = child.stdout.take() else {
        stop(&mut child).await;
        return Err(check_failed());
    };
    let mut bytes = Vec::new();
    let mut limited = (&mut stdout).take((OUTPUT_CAP + 1) as u64);
    if limited.read_to_end(&mut bytes).await.is_err() || bytes.len() > OUTPUT_CAP {
        stop(&mut child).await;
        return Err(check_failed());
    }
    match child.wait().await {
        Ok(status) => Ok((status.code(), bytes)),
        Err(_) => {
            stop(&mut child).await;
            Err(check_failed())
        }
    }
}

async fn stop(child: &mut Child) {
    let _ = child.kill().await;
    let _ = child.wait().await;
}

fn parse_lsof(bytes: &[u8]) -> Result<Vec<u32>, CoreError> {
    let text = std::str::from_utf8(bytes).map_err(|_| check_failed())?;
    let mut pids = Vec::new();
    for line in text.lines() {
        let (field, value) = match line.split_at_checked(1) {
            Some(parts) => parts,
            None => return Err(check_failed()),
        };
        if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(check_failed());
        }
        if field == "f" {
            continue;
        }
        if field != "p" {
            return Err(check_failed());
        }
        let pid = value.parse::<u32>().map_err(|_| check_failed())?;
        if !pids.contains(&pid) {
            pids.push(pid);
        }
    }
    pids.sort_unstable();
    Ok(pids)
}

fn parse_ps(bytes: &[u8], wanted: &[u32]) -> Result<Vec<String>, CoreError> {
    let text = std::str::from_utf8(bytes).map_err(|_| check_failed())?;
    let mut rows: Vec<(u32, String)> = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let after_spaces = line.trim_start_matches(' ');
        let digit_end = match after_spaces.find(|ch: char| !ch.is_ascii_digit()) {
            Some(index) if index > 0 => index,
            _ => return Err(check_failed()),
        };
        let pid = after_spaces[..digit_end]
            .parse::<u32>()
            .map_err(|_| check_failed())?;
        let after_pid = &after_spaces[digit_end..];
        if !after_pid.starts_with(' ') {
            return Err(check_failed());
        }
        let path = after_pid.trim_start_matches(' ');
        if path.is_empty() {
            return Err(check_failed());
        }
        rows.push((pid, path.to_string()));
    }
    let mut paths = Vec::new();
    for pid in wanted {
        let found = rows
            .iter()
            .find(|(row_pid, _)| row_pid == pid)
            .map(|(_, path)| path.clone());
        match found {
            Some(path) => paths.push(path),
            None => return Err(check_failed()),
        }
    }
    Ok(paths)
}

async fn probe(port: u16) -> Result<(), CoreError> {
    let v4 = IpAddr::V4(Ipv4Addr::LOCALHOST);
    let v6 = IpAddr::V6(Ipv6Addr::LOCALHOST);
    let (a, b) = tokio::join!(connect_probe(v4, port), connect_probe(v6, port));
    if a || b {
        Err(CoreError::new(ErrorCode::PortBlocked, SYSTEM_USES))
    } else {
        Ok(())
    }
}

async fn connect_probe(ip: IpAddr, port: u16) -> bool {
    let address = SocketAddr::new(ip, port);
    matches!(
        tokio::time::timeout(PROBE_LIMIT, TcpStream::connect(address)).await,
        Ok(Ok(_stream))
    )
}

fn check_failed() -> CoreError {
    CoreError::new(ErrorCode::BackendFailed, CHECK_FAILED)
}

fn protected_uses() -> CoreError {
    CoreError::new(ErrorCode::PortBlocked, PROTECTED_USES)
}
