//! Long-running shell processes of the fake desktop.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};

use crate::support::grpc_web::{field_bytes, field_msg, field_varint};

mod connect;
mod list;
mod start;

pub(super) use connect::connect;
pub(super) use list::{list_after_wait, signal};
pub(super) use start::start;

const SCROLLBACK_CAP: usize = 262_144;

#[derive(Clone)]
pub(super) struct EndInfo {
    pub(super) exit_code: Option<i32>,
    pub(super) signal: Option<i32>,
    pub(super) timed_out: bool,
    pub(super) error: Option<String>,
}

#[derive(Clone)]
pub(super) struct Chunk {
    pub(super) offset: u64,
    pub(super) kind: u8,
    pub(super) data: Vec<u8>,
}

pub(super) enum SubMsg {
    Data(Chunk),
    End(EndInfo),
}

pub(super) enum Control {
    Signal(i32),
}

pub(super) struct ProcState {
    pub(super) running: bool,
    pub(super) end: Option<EndInfo>,
    pub(super) chunks: VecDeque<Chunk>,
    pub(super) retained: usize,
    pub(super) scrollback_start: u64,
    pub(super) output_end: u64,
    pub(super) subscribers: Vec<UnboundedSender<SubMsg>>,
}

pub(super) struct Proc {
    pub(super) pid: u32,
    pub(super) tag: String,
    pub(super) seq: u64,
    pub(super) kill_on_disconnect: bool,
    pub(super) state: Mutex<ProcState>,
    pub(super) control: UnboundedSender<Control>,
}

impl Proc {
    pub(super) fn lock(&self) -> MutexGuard<'_, ProcState> {
        match self.state.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    pub(super) fn push(&self, kind: u8, bytes: Vec<u8>) {
        if bytes.is_empty() {
            return;
        }
        let mut state = self.lock();
        if !state.running {
            return;
        }
        let offset = state.output_end;
        let len = bytes.len();
        state.output_end = state.output_end.saturating_add(len as u64);
        state.retained = state.retained.saturating_add(len);
        let notify = Chunk {
            offset,
            kind,
            data: bytes.clone(),
        };
        state.chunks.push_back(Chunk {
            offset,
            kind,
            data: bytes,
        });
        while state.retained > SCROLLBACK_CAP {
            let Some(old) = state.chunks.pop_front() else {
                break;
            };
            state.retained = state.retained.saturating_sub(old.data.len());
            state.scrollback_start = old.offset + old.data.len() as u64;
        }
        if state.chunks.is_empty() {
            state.scrollback_start = state.output_end;
        }
        state
            .subscribers
            .retain(|tx| tx.send(SubMsg::Data(notify.clone())).is_ok());
    }

    pub(super) fn finish(&self, end: EndInfo) {
        let mut state = self.lock();
        if !state.running {
            return;
        }
        state.running = false;
        state.end = Some(end.clone());
        let subscribers = std::mem::take(&mut state.subscribers);
        drop(state);
        for tx in subscribers {
            let _ = tx.send(SubMsg::End(end.clone()));
        }
    }

    pub(super) fn subscribe(&self) -> (UnboundedSender<SubMsg>, UnboundedReceiver<SubMsg>) {
        let (tx, rx) = mpsc::unbounded_channel();
        let mut state = self.lock();
        state.subscribers.push(tx.clone());
        (tx, rx)
    }
}

pub(crate) struct Registry {
    procs: Mutex<Vec<Arc<Proc>>>,
    next_seq: AtomicU64,
    events: Mutex<Vec<String>>,
    pub(super) ignore_term: AtomicBool,
    pub(super) wrong_list_tag: AtomicBool,
    pub(super) hang_attach: AtomicBool,
    pub(super) list_delay_ms: AtomicU64,
    pub(super) list_failures: AtomicUsize,
}

impl Registry {
    pub(super) fn new() -> Self {
        Self {
            procs: Mutex::new(Vec::new()),
            next_seq: AtomicU64::new(1),
            events: Mutex::new(Vec::new()),
            ignore_term: AtomicBool::new(false),
            wrong_list_tag: AtomicBool::new(false),
            hang_attach: AtomicBool::new(false),
            list_delay_ms: AtomicU64::new(0),
            list_failures: AtomicUsize::new(0),
        }
    }

    pub(super) fn next_seq(&self) -> u64 {
        self.next_seq.fetch_add(1, Ordering::SeqCst)
    }

    pub(super) fn add(&self, proc: Arc<Proc>) {
        if let Ok(mut procs) = self.procs.lock() {
            procs.push(proc);
        }
    }

    pub(super) fn event(&self, text: String) {
        if let Ok(mut events) = self.events.lock() {
            events.push(text);
        }
    }

    pub(super) fn all(&self) -> Vec<Arc<Proc>> {
        let mut procs = match self.procs.lock() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        };
        procs.sort_by_key(|proc| std::cmp::Reverse(proc.seq));
        procs
    }

    pub(super) fn find(&self, selector: &[(u32, super::http::Val<'_>)]) -> Option<Arc<Proc>> {
        let procs = self.all();
        if let Some(pid) = super::http::value_varint(selector, 1) {
            return procs.into_iter().find(|proc| u64::from(proc.pid) == pid);
        }
        let tag = super::http::value_str(selector, 2)?;
        procs.into_iter().find(|proc| proc.tag == tag)
    }

    pub(super) fn kill_all(&self) {
        for proc in self.all() {
            if proc.lock().running {
                start::signal_group(proc.pid, 9);
            }
        }
    }
}

impl super::FakeDesktop {
    pub fn ignore_term(&self, ignore: bool) {
        self.inner
            .managed
            .ignore_term
            .store(ignore, Ordering::SeqCst);
    }

    pub fn wrong_list_tag(&self, wrong: bool) {
        self.inner
            .managed
            .wrong_list_tag
            .store(wrong, Ordering::SeqCst);
    }

    pub fn hang_attach(&self, hang: bool) {
        self.inner.managed.hang_attach.store(hang, Ordering::SeqCst);
    }

    /// Every list request takes this long from now on.
    pub fn list_delay(&self, delay: std::time::Duration) {
        let delay = delay.as_millis() as u64;
        self.inner
            .managed
            .list_delay_ms
            .store(delay, Ordering::SeqCst);
    }

    /// The next list requests fail.
    pub fn fail_lists(&self, count: usize) {
        self.inner
            .managed
            .list_failures
            .store(count, Ordering::SeqCst);
    }

    pub fn managed_events(&self) -> Vec<String> {
        match self.inner.managed.events.lock() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    pub fn managed_state(&self, tag: &str) -> Option<(bool, Option<i32>)> {
        let procs = self.inner.managed.all();
        let proc = procs.into_iter().find(|proc| proc.tag == tag)?;
        let state = proc.lock();
        Some((
            state.running,
            state.end.as_ref().and_then(|end| end.exit_code),
        ))
    }

    pub fn active_processes(&self) -> usize {
        let guest = match self.inner.processes.lock() {
            Ok(guard) => guard.len(),
            Err(poisoned) => poisoned.into_inner().len(),
        };
        let managed = self
            .inner
            .managed
            .all()
            .into_iter()
            .filter(|proc| proc.lock().running)
            .count();
        guest + managed
    }

    pub fn managed_pids(&self, tag: &str) -> Vec<u32> {
        self.inner
            .managed
            .all()
            .into_iter()
            .filter(|proc| proc.tag == tag)
            .map(|proc| proc.pid)
            .collect()
    }
}

pub(super) fn process_info(proc: &Proc, state: &ProcState) -> Vec<u8> {
    let mut info = Vec::new();
    field_varint(&mut info, 1, u64::from(proc.pid));
    if !proc.tag.is_empty() {
        field_bytes(&mut info, 2, proc.tag.as_bytes());
    }
    field_varint(&mut info, 5, if state.running { 1 } else { 2 });
    if let Some(end) = &state.end {
        let mut message = Vec::new();
        if let Some(code) = end.exit_code {
            field_varint(&mut message, 1, code as u64);
        }
        if let Some(signal) = end.signal {
            field_varint(&mut message, 2, signal as u64);
            field_varint(&mut message, 7, signal as u64);
            let name = signal_name(signal);
            if !name.is_empty() {
                field_bytes(&mut message, 8, name.as_bytes());
            }
        }
        field_msg(&mut info, 6, &message);
    }
    field_varint(&mut info, 8, state.scrollback_start);
    field_varint(&mut info, 9, state.output_end);
    info
}

pub(super) fn signal_name(signal: i32) -> &'static str {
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
