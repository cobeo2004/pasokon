//! One run's Space, epoch, call count, slots and takeover lock.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::{RwLock, Semaphore};

use super::clock::Clock;
use super::issued::{ErrorTable, Issued};
use super::limits::{MAX_CONCURRENT, MAX_IMAGES, SPACE_INFO_LIMIT_SECONDS};
use super::report::{Image, Report};
use super::stop::Stop;
use super::text::Logs;
use crate::client::DaemonClient;

const BAD_ANSWER: &str = "The service gave an answer pasokon does not understand.";

pub struct Session {
    pub client: DaemonClient,
    epoch: AtomicU64,
    next_call: AtomicUsize,
    calls_made: AtomicUsize,
    pub(super) active: AtomicUsize,
    note_flag: AtomicBool,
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
        let answer = match client
            .call(
                "space_info",
                json!({}),
                Duration::from_secs(SPACE_INFO_LIMIT_SECONDS),
            )
            .await
        {
            Ok(answer) => answer,
            Err(error) => return Err(Report::fixed(&error.code, &error.message)),
        };
        let note_waiting = answer.note_waiting;
        let info = answer.result;
        let Some(id) = info.get("id").and_then(Value::as_str) else {
            return Err(Report::fixed("backend_failed", BAD_ANSWER).with_note_waiting(note_waiting));
        };
        match info.get("control").and_then(Value::as_str) {
            Some("agent") => {}
            Some(_) => {
                return Err(Report::fixed("human_in_control", "Human is in control.")
                    .with_note_waiting(note_waiting));
            }
            None => {
                return Err(
                    Report::fixed("backend_failed", BAD_ANSWER).with_note_waiting(note_waiting)
                );
            }
        }
        let Some(epoch) = info.get("epoch").and_then(Value::as_u64) else {
            return Err(Report::fixed("backend_failed", BAD_ANSWER).with_note_waiting(note_waiting));
        };
        let stop = Arc::new(Stop::new());
        let clock = Arc::new(Clock::new(timeout));
        Ok(Arc::new(Session {
            client: client.for_space(id),
            epoch: AtomicU64::new(epoch),
            next_call: AtomicUsize::new(0),
            calls_made: AtomicUsize::new(0),
            active: AtomicUsize::new(0),
            note_flag: AtomicBool::new(note_waiting),
            slots: Semaphore::new(MAX_CONCURRENT),
            takeover: RwLock::new(()),
            clock,
            stop,
            on_takeover,
            errors: Mutex::new(ErrorTable::new()),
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

    pub fn note_waiting(&self) -> bool {
        self.note_flag.load(Ordering::SeqCst)
    }

    pub fn mark_note_waiting(&self) {
        self.note_flag.store(true, Ordering::SeqCst);
    }

    pub fn clear_note_waiting(&self) {
        self.note_flag.store(false, Ordering::SeqCst);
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
        table.issue(code, message, tool)
    }

    pub fn issued(&self, id: u64) -> Option<Issued> {
        let table = match self.errors.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        table.issued(id)
    }

    pub fn add_image(&self, image: Image) -> Result<u64, ()> {
        let mut images = match self.images.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        if self.stop.is_set() || images.len() >= MAX_IMAGES {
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

    /// Keeps one log line; after a stop nothing the script still says counts.
    pub fn push_log(&self, line: String) {
        if self.stop.is_set() {
            return;
        }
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
