//! Running the real guest Python locally with the temporary `/workspace` folder.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use serde_json::Value;
use std::process::Stdio;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::net::tcp::OwnedWriteHalf;
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::mpsc::{self, UnboundedSender};

use super::http;
use super::{HoldWhen, Inner};
use crate::support::grpc_web::{field_bytes, field_msg, field_varint};

pub(super) enum ProcMsg {
    Input(Vec<u8>),
    Close,
    Signal(i32),
}

pub(crate) struct ProcRef {
    pub(super) tag: String,
    pub(super) tx: UnboundedSender<ProcMsg>,
}

enum OutMsg {
    Data(u8, Vec<u8>),
    Closed(u8),
}

fn start_msg(pid: u32, tag: &str) -> Vec<u8> {
    let mut start = Vec::new();
    field_varint(&mut start, 1, u64::from(pid));
    if !tag.is_empty() {
        field_bytes(&mut start, 2, tag.as_bytes());
    }
    let mut event = Vec::new();
    field_msg(&mut event, 1, &start);
    let mut answer = Vec::new();
    field_msg(&mut answer, 1, &event);
    answer
}

fn data_msg(offset: u64, kind: u8, bytes: &[u8]) -> Vec<u8> {
    let mut data = Vec::new();
    field_varint(&mut data, 1, offset);
    if kind == 0 {
        field_bytes(&mut data, 2, bytes);
    } else {
        field_bytes(&mut data, 3, bytes);
    }
    let mut event = Vec::new();
    field_msg(&mut event, 2, &data);
    let mut answer = Vec::new();
    field_msg(&mut answer, 1, &event);
    answer
}

fn end_msg(code: Option<i32>, signal: Option<i32>, error: Option<&str>) -> Vec<u8> {
    let mut end = Vec::new();
    if let Some(code) = code {
        field_varint(&mut end, 1, code as u64);
    }
    if let Some(signal) = signal {
        field_varint(&mut end, 2, signal as u64);
        field_varint(&mut end, 7, signal as u64);
        let name = signal_name(signal);
        if !name.is_empty() {
            field_bytes(&mut end, 8, name.as_bytes());
        }
    }
    if let Some(error) = error {
        field_bytes(&mut end, 4, error.as_bytes());
    }
    let mut event = Vec::new();
    field_msg(&mut event, 3, &end);
    let mut answer = Vec::new();
    field_msg(&mut answer, 1, &event);
    answer
}

fn signal_name(signal: i32) -> &'static str {
    match signal {
        1 => "HUP",
        2 => "INT",
        3 => "QUIT",
        9 => "KILL",
        10 => "USR1",
        12 => "USR2",
        15 => "TERM",
        18 => "CONT",
        19 => "STOP",
        20 => "TSTP",
        28 => "WINCH",
        _ => "",
    }
}

fn forget(inner: &Inner, pid: u32) {
    if let Ok(mut processes) = inner.processes.lock() {
        processes.remove(&pid);
    }
}

fn find(inner: &Inner, selector: &[(u32, http::Val<'_>)]) -> Option<UnboundedSender<ProcMsg>> {
    let processes = inner.processes.lock().ok()?;
    if let Some(pid) = http::value_varint(selector, 1) {
        return processes.get(&(pid as u32)).map(|entry| entry.tx.clone());
    }
    let tag = http::value_str(selector, 2)?;
    processes
        .values()
        .find(|entry| entry.tag == tag)
        .map(|entry| entry.tx.clone())
}

pub(super) fn send_input(inner: &Inner, payload: &[u8]) {
    let fields = http::parse_fields(payload);
    let Some(selector) = http::value_bytes(&fields, 1) else {
        return;
    };
    let selector = http::parse_fields(selector);
    let Some(input) = http::value_bytes(&fields, 2) else {
        return;
    };
    let input = http::parse_fields(input);
    let data = http::value_bytes(&input, 1).unwrap_or(&[]).to_vec();
    if let Some(tx) = find(inner, &selector) {
        let _ = tx.send(ProcMsg::Input(data));
    }
}

pub(super) fn close_stdin(inner: &Inner, payload: &[u8]) {
    let fields = http::parse_fields(payload);
    let Some(selector) = http::value_bytes(&fields, 1) else {
        return;
    };
    let selector = http::parse_fields(selector);
    if let Some(tx) = find(inner, &selector) {
        let _ = tx.send(ProcMsg::Close);
    }
}

pub(super) fn signal_process(inner: &Inner, payload: &[u8]) {
    let fields = http::parse_fields(payload);
    let Some(selector) = http::value_bytes(&fields, 1) else {
        return;
    };
    let selector = http::parse_fields(selector);
    let signal = http::value_varint(&fields, 2).unwrap_or(9) as i32;
    if let Some(tx) = find(inner, &selector) {
        let _ = tx.send(ProcMsg::Signal(signal));
    }
}

fn spawn_reader<R: AsyncRead + Unpin + Send + 'static>(
    mut reader: R,
    kind: u8,
    tx: UnboundedSender<OutMsg>,
) {
    tokio::spawn(async move {
        let mut buf = [0u8; 8192];
        loop {
            match reader.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(count) => {
                    if tx.send(OutMsg::Data(kind, buf[..count].to_vec())).is_err() {
                        break;
                    }
                }
            }
        }
        let _ = tx.send(OutMsg::Closed(kind));
    });
}

async fn emit_end(write: &mut OwnedWriteHalf, code: Option<i32>, signal: Option<i32>) {
    let message = match code {
        Some(code) => end_msg(Some(code), None, None),
        None => end_msg(None, Some(signal.unwrap_or(9)), None),
    };
    let _ = http::stream_message(write, &message).await;
    let _ = http::stream_end(write).await;
}

pub(super) async fn start(
    inner: Arc<Inner>,
    mut write: OwnedWriteHalf,
    payload: &[u8],
) -> std::io::Result<()> {
    let fields = http::parse_fields(payload);
    let config = http::value_bytes(&fields, 1)
        .map(http::parse_fields)
        .unwrap_or_default();
    let command = http::value_str(&config, 1).unwrap_or_default();
    if command != "python3" {
        return super::managed::start(inner, write, payload).await;
    }
    let args = http::all_strings(&config, 2);
    let tag = http::value_str(&fields, 3).unwrap_or_default();
    let stdin_on = http::value_varint(&fields, 4).unwrap_or(0) != 0;
    let pid = inner.next_pid.fetch_add(1, Ordering::SeqCst);
    inner.starts.fetch_add(1, Ordering::SeqCst);
    http::stream_headers(&mut write).await?;
    if http::stream_message(&mut write, &start_msg(pid, &tag))
        .await
        .is_err()
    {
        return Ok(());
    }
    if inner.missing_python.load(Ordering::SeqCst) {
        let message = end_msg(None, None, Some("executable not found: python3"));
        let _ = http::stream_message(&mut write, &message).await;
        let _ = http::stream_end(&mut write).await;
        return Ok(());
    }
    let (tx, mut rx) = mpsc::unbounded_channel();
    if let Ok(mut processes) = inner.processes.lock() {
        processes.insert(
            pid,
            ProcRef {
                tag: tag.clone(),
                tx,
            },
        );
    }
    let mut input: Option<Vec<u8>> = None;
    while input.is_none() {
        match rx.recv().await {
            Some(ProcMsg::Input(data)) => input = Some(data),
            Some(ProcMsg::Signal(signal)) => {
                forget(&inner, pid);
                emit_end(&mut write, None, Some(signal)).await;
                return Ok(());
            }
            Some(ProcMsg::Close) => {}
            None => break,
        }
    }
    let Some(mut data) = input else {
        forget(&inner, pid);
        let _ = http::stream_end(&mut write).await;
        return Ok(());
    };
    let request: Value = match serde_json::from_slice(&data) {
        Ok(value) => value,
        Err(_) => {
            forget(&inner, pid);
            let message = end_msg(Some(1), None, None);
            let _ = http::stream_message(&mut write, &message).await;
            let _ = http::stream_end(&mut write).await;
            return Ok(());
        }
    };
    inner.record(request.clone());
    let op = request
        .get("op")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if let Some(action) = inner.take_action(&op) {
        action();
    }
    if let Some(answer) = inner.take_override(&op) {
        let bytes = http::answer_bytes(&answer);
        let _ = http::stream_message(&mut write, &data_msg(0, 0, &bytes)).await;
        let _ = http::stream_message(&mut write, &end_msg(Some(0), None, None)).await;
        let _ = http::stream_end(&mut write).await;
        forget(&inner, pid);
        return Ok(());
    }
    if let Some(hold) = inner.take_hold(&HoldWhen::Op(op)) {
        hold.entered.send_replace(true);
        let mut released = hold.released.clone();
        super::wait_flag(&mut released).await;
    }
    let mut signal: Option<i32> = None;
    let mut closed = false;
    while let Ok(message) = rx.try_recv() {
        match message {
            ProcMsg::Input(extra) => data.extend_from_slice(&extra),
            ProcMsg::Close => closed = true,
            ProcMsg::Signal(value) => signal = Some(value),
        }
    }
    if let Some(signal) = signal {
        forget(&inner, pid);
        emit_end(&mut write, None, Some(signal)).await;
        return Ok(());
    }
    let program = command;
    let mut process = Command::new(&program);
    process.args(&args);
    if program == "python3" {
        process.arg(&inner.root);
    }
    process
        .stdin(if stdin_on {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = match process.spawn() {
        Ok(child) => child,
        Err(_) => {
            forget(&inner, pid);
            let message = end_msg(None, None, Some("executable not found: python3"));
            let _ = http::stream_message(&mut write, &message).await;
            let _ = http::stream_end(&mut write).await;
            return Ok(());
        }
    };
    let mut stdin: Option<ChildStdin> = child.stdin.take();
    if let Some(handle) = stdin.as_mut() {
        let _ = handle.write_all(&data).await;
        let _ = handle.flush().await;
    }
    if closed {
        stdin.take();
    }
    let (out_tx, mut out_rx) = mpsc::unbounded_channel();
    if let Some(stdout) = child.stdout.take() {
        spawn_reader(stdout, 0, out_tx.clone());
    }
    if let Some(stderr) = child.stderr.take() {
        spawn_reader(stderr, 1, out_tx.clone());
    }
    drop(out_tx);
    run_child(&mut write, &mut child, &mut stdin, &mut rx, &mut out_rx).await;
    forget(&inner, pid);
    Ok(())
}

async fn run_child(
    write: &mut OwnedWriteHalf,
    child: &mut Child,
    stdin: &mut Option<ChildStdin>,
    input: &mut mpsc::UnboundedReceiver<ProcMsg>,
    output: &mut mpsc::UnboundedReceiver<OutMsg>,
) {
    let mut open = [true, true];
    let mut offset = 0u64;
    let mut exited: Option<std::process::ExitStatus> = None;
    let mut signalled: Option<i32> = None;
    let mut broken = false;
    while exited.is_none() || open[0] || open[1] {
        tokio::select! {
            message = output.recv(), if open[0] || open[1] => match message {
                Some(OutMsg::Data(kind, bytes)) => {
                    let frame = data_msg(offset, kind, &bytes);
                    offset = offset.saturating_add(bytes.len() as u64);
                    if http::stream_message(write, &frame).await.is_err() {
                        broken = true;
                        let _ = child.start_kill();
                    }
                }
                Some(OutMsg::Closed(kind)) => open[usize::from(kind)] = false,
                None => open = [false, false],
            },
            message = input.recv() => match message {
                Some(ProcMsg::Input(bytes)) => {
                    if let Some(handle) = stdin.as_mut() {
                        let _ = handle.write_all(&bytes).await;
                        let _ = handle.flush().await;
                    }
                }
                Some(ProcMsg::Close) => {
                    stdin.take();
                }
                Some(ProcMsg::Signal(signal)) => {
                    signalled = Some(signal);
                    let _ = child.start_kill();
                }
                None => {}
            },
            _ = tokio::time::sleep(Duration::from_millis(5)), if exited.is_none() => {
                if let Ok(Some(status)) = child.try_wait() {
                    exited = Some(status);
                }
            },
        }
    }
    if broken {
        return;
    }
    let code = exited.and_then(|status| status.code());
    if let Some(code) = code {
        emit_end(write, Some(code), None).await;
    } else {
        emit_end(write, None, Some(signalled.unwrap_or(9))).await;
    }
}
