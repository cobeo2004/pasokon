#![allow(dead_code)]
//! A fake cua-spacesd that runs the real Python guest on a temporary folder.

use std::collections::{HashMap, VecDeque};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::Value;
use tokio::net::TcpListener;
use tokio::sync::watch;

mod fs;
mod http;
mod managed;
mod process;
mod upload;

/// What an upload's bytes are changed into before the guest reads them.
#[derive(Clone, Copy)]
pub enum Corrupt {
    /// Flip one bit in the middle.
    Flip,
    /// Drop the last bytes of the stream.
    Truncate,
}

/// What kind of event a test wants to hold.
#[derive(Clone)]
pub(super) enum HoldWhen {
    Op(String),
    Upload(String),
    Start(String),
    List,
}

pub(super) struct ActiveHold {
    pub(super) when: HoldWhen,
    pub(super) entered: watch::Sender<bool>,
    pub(super) released: watch::Receiver<bool>,
}

/// The test-side handle of one held event.
pub struct HoldHandle {
    entered: watch::Receiver<bool>,
    released: watch::Sender<bool>,
}

impl HoldHandle {
    pub async fn wait_entered(&mut self) {
        wait_flag(&mut self.entered).await;
    }

    pub fn release(&self) {
        self.released.send_replace(true);
    }
}

pub(super) async fn wait_flag(receiver: &mut watch::Receiver<bool>) {
    while !*receiver.borrow() {
        if receiver.changed().await.is_err() {
            return;
        }
    }
}

pub(super) struct Inner {
    pub(super) root: PathBuf,
    pub(super) next_pid: AtomicU32,
    pub(super) starts: AtomicUsize,
    pub(super) missing_python: AtomicBool,
    pub(super) managed: managed::Registry,
    pub(super) uploads: Mutex<HashMap<String, upload::Upload>>,
    pub(super) processes: Mutex<HashMap<u32, process::ProcRef>>,
    pub(super) requests: Mutex<Vec<Value>>,
    pub(super) uploaded: Mutex<Vec<String>>,
    holds: Mutex<Vec<ActiveHold>>,
    actions: Mutex<Vec<(String, Action)>>,
    overrides: Mutex<HashMap<String, VecDeque<Value>>>,
    corrupt: Mutex<Option<Corrupt>>,
}

type Action = Box<dyn FnOnce() + Send>;

impl Inner {
    pub(super) fn record(&self, request: Value) {
        if let Ok(mut guard) = self.requests.lock() {
            guard.push(request);
        }
    }

    pub(super) fn take_action(&self, op: &str) -> Option<Box<dyn FnOnce() + Send>> {
        let mut guard = self.actions.lock().ok()?;
        let index = guard.iter().position(|(name, _)| name == op)?;
        Some(guard.remove(index).1)
    }

    pub(super) fn take_override(&self, op: &str) -> Option<Value> {
        let mut guard = self.overrides.lock().ok()?;
        guard.get_mut(op)?.pop_front()
    }

    pub(super) fn take_hold(&self, actual: &HoldWhen) -> Option<ActiveHold> {
        let mut guard = self.holds.lock().ok()?;
        let index = guard.iter().position(|hold| match (&hold.when, actual) {
            (HoldWhen::Op(wanted), HoldWhen::Op(op)) => wanted == op,
            (HoldWhen::Upload(needle), HoldWhen::Upload(path)) => path.contains(needle),
            (HoldWhen::Start(wanted), HoldWhen::Start(tag)) => wanted == tag,
            (HoldWhen::List, HoldWhen::List) => true,
            _ => false,
        })?;
        Some(guard.remove(index))
    }

    pub(super) fn corrupted(&self, path: &str) -> Option<Corrupt> {
        if !path.contains("/parts/") {
            return None;
        }
        *self.corrupt.lock().ok()?
    }
}

pub struct FakeDesktop {
    pub(super) inner: Arc<Inner>,
    addr: SocketAddr,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for FakeDesktop {
    fn drop(&mut self) {
        self.inner.managed.kill_all();
        self.task.abort();
    }
}

impl FakeDesktop {
    pub async fn start(root: PathBuf) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind fake");
        let addr = listener.local_addr().expect("fake addr");
        let inner = Arc::new(Inner {
            root,
            next_pid: AtomicU32::new(1000),
            starts: AtomicUsize::new(0),
            missing_python: AtomicBool::new(false),
            managed: managed::Registry::new(),
            uploads: Mutex::new(HashMap::new()),
            processes: Mutex::new(HashMap::new()),
            requests: Mutex::new(Vec::new()),
            uploaded: Mutex::new(Vec::new()),
            holds: Mutex::new(Vec::new()),
            actions: Mutex::new(Vec::new()),
            overrides: Mutex::new(HashMap::new()),
            corrupt: Mutex::new(None),
        });
        let accept_inner = Arc::clone(&inner);
        let task = tokio::spawn(async move { http::serve(listener, accept_inner).await });
        Self { inner, addr, task }
    }

    pub fn url(&self) -> String {
        format!("http://{}", self.addr)
    }

    pub fn root(&self) -> &Path {
        &self.inner.root
    }

    pub fn hold_op(&self, op: &str) -> HoldHandle {
        self.add_hold(HoldWhen::Op(op.to_string()))
    }

    pub fn hold_upload(&self, needle: &str) -> HoldHandle {
        self.add_hold(HoldWhen::Upload(needle.to_string()))
    }

    pub fn hold_start(&self, tag: &str) -> HoldHandle {
        self.add_hold(HoldWhen::Start(tag.to_string()))
    }

    pub fn hold_list(&self) -> HoldHandle {
        self.add_hold(HoldWhen::List)
    }

    fn add_hold(&self, when: HoldWhen) -> HoldHandle {
        let (entered_tx, entered_rx) = watch::channel(false);
        let (released_tx, released_rx) = watch::channel(false);
        let hold = ActiveHold {
            when,
            entered: entered_tx,
            released: released_rx,
        };
        self.inner.holds.lock().expect("holds").push(hold);
        HoldHandle {
            entered: entered_rx,
            released: released_tx,
        }
    }

    pub fn on_op(&self, op: &str, action: impl FnOnce() + Send + 'static) {
        self.inner
            .actions
            .lock()
            .expect("actions")
            .push((op.to_string(), Box::new(action)));
    }

    pub fn answer_op(&self, op: &str, answer: Value) {
        self.inner
            .overrides
            .lock()
            .expect("overrides")
            .entry(op.to_string())
            .or_default()
            .push_back(answer);
    }

    pub fn corrupt_parts(&self, mode: Option<Corrupt>) {
        *self.inner.corrupt.lock().expect("corrupt") = mode;
    }

    pub fn set_missing_python(&self) {
        self.inner.missing_python.store(true, Ordering::SeqCst);
    }

    pub fn starts(&self) -> usize {
        self.inner.starts.load(Ordering::SeqCst)
    }

    pub fn requests(&self) -> Vec<Value> {
        self.inner.requests.lock().expect("requests").clone()
    }

    pub fn uploaded_paths(&self) -> Vec<String> {
        self.inner.uploaded.lock().expect("uploaded").clone()
    }
}

pub async fn wait_for<T>(mut check: impl FnMut() -> Option<T>) -> T {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(value) = check() {
            return value;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "condition timed out"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}
