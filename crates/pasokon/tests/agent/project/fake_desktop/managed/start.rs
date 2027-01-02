//! Starting a long-running shell process in the fake desktop.

use std::os::unix::process::ExitStatusExt as _;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::net::tcp::OwnedWriteHalf;
use tokio::process::{Child, Command};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};

use super::super::{HoldWhen, Inner, http};
use super::connect::{data_msg, end_msg, start_event};
use super::{Control, EndInfo, Proc, ProcState, SubMsg};

/// How long a process that has ended still counts as running while a child holds its output.
const DRAIN: Duration = Duration::from_millis(150);

/// Signals the process group of a process that this fake started and has not reaped yet.
pub(super) fn signal_group(pid: u32, signal: i32) {
    let group = i32::try_from(pid)
        .ok()
        .filter(|pid| *pid > 1)
        .and_then(rustix::process::Pid::from_raw);
    let signal = rustix::process::Signal::from_named_raw(signal);
    if let (Some(group), Some(signal)) = (group, signal) {
        let _ = rustix::process::kill_process_group(group, signal);
    }
}

enum OutMsg {
    Data(u8, Vec<u8>),
    Closed,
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
        let _ = tx.send(OutMsg::Closed);
    });
}

pub(crate) async fn start(
    inner: Arc<Inner>,
    mut write: OwnedWriteHalf,
    payload: &[u8],
) -> std::io::Result<()> {
    let fields = http::parse_fields(payload);
    let config = http::value_bytes(&fields, 1)
        .map(http::parse_fields)
        .unwrap_or_default();
    let program = http::value_str(&config, 1).unwrap_or_default();
    let args = http::all_strings(&config, 2);
    let cwd = http::value_str(&config, 4);
    let tag = http::value_str(&fields, 3).unwrap_or_default();
    let kill_on_disconnect = http::value_varint(&fields, 7).unwrap_or(0) != 0;
    let mut command = Command::new(&program);
    command.args(&args);
    if let Some(cwd) = cwd.as_deref() {
        if let Some(mapped) = http::map_path(&inner.root, cwd) {
            command.current_dir(mapped);
        } else if !cwd.is_empty() {
            command.current_dir(cwd);
        }
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .kill_on_drop(true);
    inner.starts.fetch_add(1, Ordering::SeqCst);
    let child = match command.spawn() {
        Ok(child) => child,
        Err(_) => {
            let pid = inner.next_pid.fetch_add(1, Ordering::SeqCst);
            http::stream_headers(&mut write).await?;
            let _ = http::stream_message(&mut write, &start_event(pid, &tag, 0, 0)).await;
            let end = EndInfo {
                exit_code: None,
                signal: None,
                timed_out: false,
                error: Some("executable not found".to_string()),
            };
            let _ = http::stream_message(&mut write, &end_msg(&end)).await;
            let _ = http::stream_end(&mut write).await;
            return Ok(());
        }
    };
    let pid = child.id().expect("a child just started has an id");
    let (control_tx, control_rx) = mpsc::unbounded_channel();
    let proc = Arc::new(Proc {
        pid,
        tag: tag.clone(),
        seq: inner.managed.next_seq(),
        kill_on_disconnect,
        state: std::sync::Mutex::new(ProcState {
            running: true,
            end: None,
            chunks: std::collections::VecDeque::new(),
            retained: 0,
            scrollback_start: 0,
            output_end: 0,
            subscribers: Vec::new(),
        }),
        control: control_tx,
    });
    inner.managed.add(Arc::clone(&proc));
    inner.managed.event(format!("start:{pid}:{tag}"));
    inner.record(serde_json::json!({
        "op": "start",
        "tag": tag,
        "pid": pid,
        "line": args.get(1).cloned().unwrap_or_default(),
    }));
    let (_tx, mut sub_rx) = proc.subscribe();
    tokio::spawn(run_process(Arc::clone(&proc), child, control_rx));
    if let Some(hold) = inner.take_hold(&HoldWhen::Start(tag.clone())) {
        hold.entered.send_replace(true);
        let mut released = hold.released.clone();
        super::super::wait_flag(&mut released).await;
    }
    http::stream_headers(&mut write).await?;
    if http::stream_message(&mut write, &start_event(pid, &tag, 0, 0))
        .await
        .is_err()
    {
        if kill_on_disconnect {
            let _ = proc.control.send(Control::Signal(9));
        }
        return Ok(());
    }
    while let Some(message) = sub_rx.recv().await {
        match message {
            SubMsg::Data(chunk) => {
                if http::stream_message(
                    &mut write,
                    &data_msg(chunk.offset, chunk.kind, &chunk.data),
                )
                .await
                .is_err()
                {
                    if kill_on_disconnect {
                        let _ = proc.control.send(Control::Signal(9));
                    }
                    break;
                }
            }
            SubMsg::End(end) => {
                let _ = http::stream_message(&mut write, &end_msg(&end)).await;
                let _ = http::stream_end(&mut write).await;
                break;
            }
        }
    }
    Ok(())
}

async fn run_process(proc: Arc<Proc>, mut child: Child, mut control: UnboundedReceiver<Control>) {
    let (out_tx, mut out_rx) = mpsc::unbounded_channel();
    if let Some(stdout) = child.stdout.take() {
        spawn_reader(stdout, 0, out_tx.clone());
    }
    if let Some(stderr) = child.stderr.take() {
        spawn_reader(stderr, 1, out_tx.clone());
    }
    drop(out_tx);
    let mut open = 2u32;
    let mut end: Option<EndInfo> = None;
    let mut ended_at = tokio::time::Instant::now();
    while end.is_none() || open > 0 {
        tokio::select! {
            message = out_rx.recv(), if open > 0 => match message {
                Some(OutMsg::Data(kind, bytes)) => proc.push(kind, bytes),
                Some(OutMsg::Closed) | None => open = open.saturating_sub(1),
            },
            message = control.recv(), if end.is_none() => match message {
                Some(Control::Signal(signal)) => {
                    signal_group(proc.pid, signal);
                }
                None => {}
            },
            _ = tokio::time::sleep(Duration::from_millis(5)), if end.is_none() => {
                if let Ok(Some(status)) = child.try_wait() {
                    ended_at = tokio::time::Instant::now();
                    end = Some(EndInfo {
                        exit_code: status.code(),
                        signal: status.signal(),
                        timed_out: false,
                        error: None,
                    });
                }
            },
            _ = tokio::time::sleep_until(ended_at + DRAIN), if end.is_some() => break,
        }
    }
    let end = end.unwrap_or(EndInfo {
        exit_code: Some(0),
        signal: None,
        timed_out: false,
        error: None,
    });
    proc.finish(end);
}
