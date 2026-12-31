//! Shared state and replies for the fake viewer front.
#![allow(dead_code)]

use std::collections::VecDeque;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};

use tokio::sync::watch;

use crate::support::decode::{OpenReq, ShotReq};
use crate::support::input_decode::{KeyCall, KeyboardCall, PointerCall};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenMode {
    Ok,
    Hold,
    Error(i32),
}

#[derive(Clone, Debug)]
pub enum ShotReply {
    Ok {
        bytes: Vec<u8>,
        width: u32,
        height: u32,
    },
    Error(i32),
    Hold,
}

pub type ShotHandler = Arc<dyn Fn(&ShotReq) -> ShotReply + Send + Sync>;

pub struct State {
    pub(crate) opens: Mutex<Vec<OpenReq>>,
    pub(crate) keyframes: Mutex<Vec<String>>,
    pub(crate) closes: Mutex<Vec<String>>,
    pub(crate) screenshots: Mutex<Vec<ShotReq>>,
    pub(crate) pointers: Mutex<Vec<PointerCall>>,
    pub(crate) keyboards: Mutex<Vec<KeyboardCall>>,
    pub(crate) display_reads: Mutex<u32>,
    pub(crate) display_size: Mutex<(f64, f64)>,
    pub(crate) open_mode: Mutex<OpenMode>,
    pub(crate) ticket_marker: Mutex<String>,
    pub(crate) next_session: AtomicU64,
    pub(crate) shot: Mutex<ShotHandler>,
    pub(crate) pointer_fail: Mutex<Option<i32>>,
    pub(crate) keyboard_fail: Mutex<Option<i32>>,
    pub(crate) hold_pointer_at: Mutex<Option<usize>>,
    pub(crate) hold_keyboard_at: Mutex<Option<usize>>,
    pub(crate) fail_keyboard_at: Mutex<Option<(usize, i32)>>,
    pub(crate) fail_keyboard_delivery: Mutex<bool>,
    pub(crate) refused_key: Mutex<Option<KeyCall>>,
    pub(crate) delay_pointer: Mutex<Option<(usize, Arc<tokio::sync::Notify>)>>,
    pub(crate) delay_keyboard: Mutex<Option<(usize, Arc<tokio::sync::Notify>)>>,
    pub(crate) display_fail: Mutex<Option<i32>>,
    pub(crate) display_delay: Mutex<Option<Arc<tokio::sync::Notify>>>,
    pub(crate) process_answers: Mutex<VecDeque<Vec<u8>>>,
    pub(crate) clipboard_value: Mutex<Option<String>>,
    pub(crate) clipboard_gets: Mutex<u32>,
    pub(crate) clipboard_sets: Mutex<Vec<String>>,
    pub(crate) clipboard_delay_get: Mutex<Option<Arc<tokio::sync::Notify>>>,
    pub(crate) clipboard_delay_set: Mutex<Option<Arc<tokio::sync::Notify>>>,
    pub(crate) changed: watch::Sender<u64>,
}

fn default_shot(request: &ShotReq) -> ShotReply {
    let width = if request.max_dimension == 0 {
        1280
    } else {
        request.max_dimension as u32
    };
    ShotReply::Ok {
        bytes: vec![b'J'; 1000 + request.quality as usize * 10],
        width,
        height: width * 3 / 4,
    }
}

impl State {
    pub(crate) fn new() -> Self {
        let (changed, _) = watch::channel(0u64);
        Self {
            opens: Mutex::new(Vec::new()),
            keyframes: Mutex::new(Vec::new()),
            closes: Mutex::new(Vec::new()),
            screenshots: Mutex::new(Vec::new()),
            pointers: Mutex::new(Vec::new()),
            keyboards: Mutex::new(Vec::new()),
            display_reads: Mutex::new(0),
            display_size: Mutex::new((1280.0, 800.0)),
            open_mode: Mutex::new(OpenMode::Ok),
            ticket_marker: Mutex::new("ticket-1".to_string()),
            next_session: AtomicU64::new(1),
            shot: Mutex::new(Arc::new(default_shot)),
            pointer_fail: Mutex::new(None),
            keyboard_fail: Mutex::new(None),
            hold_pointer_at: Mutex::new(None),
            hold_keyboard_at: Mutex::new(None),
            fail_keyboard_at: Mutex::new(None),
            fail_keyboard_delivery: Mutex::new(false),
            refused_key: Mutex::new(None),
            delay_pointer: Mutex::new(None),
            delay_keyboard: Mutex::new(None),
            display_fail: Mutex::new(None),
            display_delay: Mutex::new(None),
            process_answers: Mutex::new(VecDeque::new()),
            clipboard_value: Mutex::new(None),
            clipboard_gets: Mutex::new(0),
            clipboard_sets: Mutex::new(Vec::new()),
            clipboard_delay_get: Mutex::new(None),
            clipboard_delay_set: Mutex::new(None),
            changed,
        }
    }

    pub fn bump(&self) {
        self.changed
            .send_modify(|value| *value = value.wrapping_add(1));
    }

    pub async fn wait<T>(&self, mut check: impl FnMut(&Self) -> Option<T>) -> T {
        let mut receiver = self.changed.subscribe();
        loop {
            let _ = *receiver.borrow_and_update();
            if let Some(value) = check(self) {
                return value;
            }
            if receiver.changed().await.is_err() {
                std::future::pending::<()>().await;
            }
        }
    }

    pub fn set_open_mode(&self, mode: OpenMode) {
        *self.open_mode.lock().unwrap() = mode;
    }

    pub fn set_ticket_marker(&self, marker: &str) {
        *self.ticket_marker.lock().unwrap() = marker.to_string();
    }

    pub fn set_display_size(&self, width: f64, height: f64) {
        *self.display_size.lock().unwrap() = (width, height);
    }

    pub fn set_shot(&self, handler: impl Fn(&ShotReq) -> ShotReply + Send + Sync + 'static) {
        *self.shot.lock().unwrap() = Arc::new(handler);
    }

    pub fn fail_next_pointer(&self, code: i32) {
        *self.pointer_fail.lock().unwrap() = Some(code);
    }

    pub fn fail_next_keyboard(&self, code: i32) {
        *self.keyboard_fail.lock().unwrap() = Some(code);
    }

    pub fn hold_pointer_at(&self, count: usize) {
        *self.hold_pointer_at.lock().unwrap() = Some(count);
    }

    pub fn hold_keyboard_at(&self, count: usize) {
        *self.hold_keyboard_at.lock().unwrap() = Some(count);
    }

    pub fn fail_keyboard_at(&self, count: usize, code: i32) {
        *self.fail_keyboard_at.lock().unwrap() = Some((count, code));
    }

    pub fn fail_next_keyboard_delivery(&self) {
        *self.fail_keyboard_delivery.lock().unwrap() = true;
    }

    /// Refuses every press and lift of one key, like a desktop without it.
    pub fn refuse_key(&self, key: KeyCall) {
        *self.refused_key.lock().unwrap() = Some(key);
    }

    pub fn delay_pointer_at(&self, count: usize) -> Arc<tokio::sync::Notify> {
        let gate = Arc::new(tokio::sync::Notify::new());
        *self.delay_pointer.lock().unwrap() = Some((count, Arc::clone(&gate)));
        gate
    }

    pub fn delay_keyboard_at(&self, count: usize) -> Arc<tokio::sync::Notify> {
        let gate = Arc::new(tokio::sync::Notify::new());
        *self.delay_keyboard.lock().unwrap() = Some((count, Arc::clone(&gate)));
        gate
    }

    pub fn fail_next_display(&self, code: i32) {
        *self.display_fail.lock().unwrap() = Some(code);
    }

    pub fn delay_displays(&self) -> Arc<tokio::sync::Notify> {
        let gate = Arc::new(tokio::sync::Notify::new());
        *self.display_delay.lock().unwrap() = Some(Arc::clone(&gate));
        gate
    }

    pub fn push_process_answer(&self, answer: Vec<u8>) {
        self.process_answers.lock().unwrap().push_back(answer);
    }

    pub fn open_count(&self) -> usize {
        self.opens.lock().unwrap().len()
    }

    pub fn close_count(&self) -> usize {
        self.closes.lock().unwrap().len()
    }

    pub fn screenshot_count(&self) -> usize {
        self.screenshots.lock().unwrap().len()
    }

    pub fn set_clipboard_content(&self, text: Option<&str>) {
        *self.clipboard_value.lock().unwrap() = text.map(str::to_string);
    }

    pub fn clipboard_content(&self) -> Option<String> {
        self.clipboard_value.lock().unwrap().clone()
    }

    pub fn clipboard_get_count(&self) -> u32 {
        *self.clipboard_gets.lock().unwrap()
    }

    pub fn clipboard_sets(&self) -> Vec<String> {
        self.clipboard_sets.lock().unwrap().clone()
    }

    pub fn hold_next_clipboard_set(&self) -> Arc<tokio::sync::Notify> {
        let gate = Arc::new(tokio::sync::Notify::new());
        *self.clipboard_delay_set.lock().unwrap() = Some(Arc::clone(&gate));
        gate
    }

    pub fn hold_next_clipboard_get(&self) -> Arc<tokio::sync::Notify> {
        let gate = Arc::new(tokio::sync::Notify::new());
        *self.clipboard_delay_get.lock().unwrap() = Some(Arc::clone(&gate));
        gate
    }
}
