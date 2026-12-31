//! One run's Space, epoch, call count, slots and takeover lock.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::{RwLock, Semaphore};

use super::clock::Clock;
use super::limits::{MAX_CONCURRENT, MAX_IMAGES, SPACE_INFO_LIMIT_SECONDS};
use super::report::{Image, Report};
use super::stop::Stop;
use super::text::Logs;
use crate::client::DaemonClient;

const BAD_ANSWER: &str = "The service gave an answer pasokon does not understand.";

#[derive(Clone)]
pub struct Issued {
    pub id: u64,
    pub code: String,
    pub message: String,
    pub tool: Option<String>,
}

impl Issued {
    pub fn marker(&self) -> String {
        json!({
            "id": self.id,
            "code": self.code,
            "message": self.message,
            "tool": self.tool,
        })
        .to_string()
    }
}

struct ErrorTable {
    next: u64,
    entries: HashMap<u64, Issued>,
}

pub struct Session {
    pub client: DaemonClient,
    epoch: AtomicU64,
    next_call: AtomicUsize,
    calls_made: AtomicUsize,
    active: AtomicUsize,
    pub slots: Semaphore,
    pub takeover: RwLock<()>,
    clock: Arc<Clock>,
    stop: Arc<Stop>,
    on_takeover: Option<Arc<dyn Fn() + Send + Sync>>,
    errors: Mutex<ErrorTable>,
    images: Mutex<Vec<Image>>,
    logs: Mutex<Logs>,
}

impl Session {
    pub async fn open(
        client: &DaemonClient,
        timeout: Duration,
        on_takeover: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Result<Arc<Session>, Report> {
        let info = match client
            .tool(
                "space_info",
                json!({}),
                Duration::from_secs(SPACE_INFO_LIMIT_SECONDS),
            )
            .await
        {
            Ok(value) => value,
            Err(error) => return Err(Report::fixed(&error.code, &error.message)),
        };
        let Some(id) = info.get("id").and_then(Value::as_str) else {
            return Err(Report::fixed("backend_failed", BAD_ANSWER));
        };
        match info.get("control").and_then(Value::as_str) {
            Some("agent") => {}
            Some(_) => return Err(Report::fixed("human_in_control", "Human is in control.")),
            None => return Err(Report::fixed("backend_failed", BAD_ANSWER)),
        }
        let Some(epoch) = info.get("epoch").and_then(Value::as_u64) else {
            return Err(Report::fixed("backend_failed", BAD_ANSWER));
        };
        let stop = Arc::new(Stop::new());
        let clock = Arc::new(Clock::new(timeout));
        Ok(Arc::new(Session {
            client: client.for_space(id),
            epoch: AtomicU64::new(epoch),
            next_call: AtomicUsize::new(0),
            calls_made: AtomicUsize::new(0),
            active: AtomicUsize::new(0),
            slots: Semaphore::new(MAX_CONCURRENT),
            takeover: RwLock::new(()),
            clock,
            stop,
            on_takeover,
            errors: Mutex::new(ErrorTable {
                next: 1,
                entries: HashMap::new(),
            }),
            images: Mutex::new(Vec::new()),
            logs: Mutex::new(Logs::new()),
        }))
    }
}

impl Session {
    pub fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::SeqCst)
    }

    pub fn set_epoch(&self, epoch: u64) {
        self.epoch.store(epoch, Ordering::SeqCst);
    }

    pub fn next_call_number(&self) -> usize {
        self.next_call.fetch_add(1, Ordering::SeqCst) + 1
    }

    pub fn record_sent(&self) {
        self.calls_made.fetch_add(1, Ordering::SeqCst);
    }

    pub fn calls_made(&self) -> usize {
        self.calls_made.load(Ordering::SeqCst)
    }

    pub fn active(&self) -> usize {
        self.active.load(Ordering::SeqCst)
    }

    pub fn enter_active(self: &Arc<Self>) -> ActiveGuard {
        self.active.fetch_add(1, Ordering::SeqCst);
        ActiveGuard {
            session: Arc::clone(self),
        }
    }

    pub fn clock(&self) -> Arc<Clock> {
        Arc::clone(&self.clock)
    }

    pub fn stop(&self) -> Arc<Stop> {
        Arc::clone(&self.stop)
    }

    pub fn prompt_takeover(&self) {
        if let Some(callback) = &self.on_takeover {
            callback();
        }
    }

    pub fn issue(
        &self,
        code: impl Into<String>,
        message: impl Into<String>,
        tool: Option<&str>,
    ) -> Issued {
        let mut table = match self.errors.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        let id = table.next;
        table.next = table.next.saturating_add(1);
        let issued = Issued {
            id,
            code: code.into(),
            message: message.into(),
            tool: tool.map(str::to_string),
        };
        table.entries.insert(id, issued.clone());
        issued
    }

    pub fn issued(&self, id: u64) -> Option<Issued> {
        let table = match self.errors.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        table.entries.get(&id).cloned()
    }

    pub fn add_image(&self, image: Image) -> Result<u64, ()> {
        let mut images = match self.images.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        if images.len() >= MAX_IMAGES {
            return Err(());
        }
        images.push(image);
        Ok(images.len() as u64)
    }

    pub fn report_images(&self) -> Vec<Image> {
        let images = match self.images.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        images.clone()
    }

    pub fn push_log(&self, line: String) {
        let mut logs = match self.logs.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        logs.push(line);
    }

    pub fn logs(&self) -> Logs {
        let logs = match self.logs.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        logs.clone()
    }
}
pub struct ActiveGuard {
    session: Arc<Session>,
}

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        self.session.active.fetch_sub(1, Ordering::SeqCst);
    }
}

pub struct WaitActive {
    pub session: Arc<Session>,
}
impl Future for WaitActive {
    type Output = ();

    fn poll(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Self::Output> {
        if self.session.active() == 0 {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}
