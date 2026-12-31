//! Log text and the final result and log size cap.

use std::sync::Arc;

use rquickjs::{Ctx, Function};
use serde_json::Value;

use super::limits::{LOGS_GUARANTEE, TEXT_BYTES};
use super::session::Session;

/// Log lines collected while the script runs.
#[derive(Clone)]
pub struct Logs {
    entries: Vec<String>,
    bytes: usize,
    cut: bool,
}

impl Logs {
    /// An empty log buffer.
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            bytes: 0,
            cut: false,
        }
    }

    /// Adds one line, stopping at the running limit.
    pub fn push(&mut self, line: String) {
        if self.bytes >= TEXT_BYTES {
            self.cut = true;
            return;
        }
        let room = TEXT_BYTES - self.bytes;
        if line.len() <= room {
            self.bytes += line.len();
            self.entries.push(line);
            return;
        }
        let prefix = prefix_chars(&line, room);
        let used = prefix.len();
        if used > 0 {
            self.bytes += used;
            self.entries.push(prefix.to_string());
        }
        self.cut = true;
    }

    /// The lines kept so far.
    pub fn entries(&self) -> &[String] {
        &self.entries
    }
}

/// The capped result and logs of one report.
pub struct Capped {
    /// The result value after capping, when the run succeeded.
    pub result: Option<Value>,
    /// The log lines after capping.
    pub logs: Vec<String>,
    /// True when any text was cut.
    pub truncated: bool,
}

/// Caps result JSON and log text together at 64 KiB.
pub fn cap(result: Option<Value>, logs: &Logs) -> Capped {
    let log_bytes: usize = logs.entries.iter().map(String::len).sum();
    let reserved = log_bytes.min(LOGS_GUARANTEE);
    let mut truncated = logs.cut;
    let (result, result_len) = match result {
        None => (None, 0usize),
        Some(value) => {
            let original = match serde_json::to_string(&value) {
                Ok(text) => text,
                Err(_) => "null".to_string(),
            };
            let budget = TEXT_BYTES.saturating_sub(reserved);
            if original.len() <= budget {
                let len = original.len();
                (Some(value), len)
            } else {
                truncated = true;
                let prefix = fit_json_string(&original, budget);
                let shortened = Value::String(prefix.to_string());
                let len = match serde_json::to_string(&shortened) {
                    Ok(text) => text.len(),
                    Err(_) => 2,
                };
                (Some(shortened), len)
            }
        }
    };
    let available = TEXT_BYTES.saturating_sub(result_len);
    let (final_logs, log_cut) = cut_logs(logs.entries(), available);
    if log_cut {
        truncated = true;
    }
    Capped {
        result,
        logs: final_logs,
        truncated,
    }
}

/// The longest prefix of `text` that fits in `max` bytes on a character border.
pub fn prefix_chars(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut end = max;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// Clips text to at most `max` characters.
pub fn clip_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    text.chars().take(max).collect()
}

fn fit_json_string(text: &str, budget: usize) -> &str {
    if budget < 2 {
        return "";
    }
    let mut used = 2usize;
    let mut end = 0usize;
    for (index, ch) in text.char_indices() {
        let cost = match ch {
            '"' | '\\' => 2,
            '\u{08}' | '\u{0c}' | '\n' | '\r' | '\t' => 2,
            ch if (ch as u32) < 0x20 => 6,
            ch => ch.len_utf8(),
        };
        if used.saturating_add(cost) > budget {
            break;
        }
        used += cost;
        end = index + ch.len_utf8();
    }
    &text[..end]
}

fn cut_logs(entries: &[String], available: usize) -> (Vec<String>, bool) {
    let mut kept = Vec::new();
    let mut used = 0usize;
    let mut cut = false;
    for entry in entries {
        if used >= available {
            cut = true;
            break;
        }
        let room = available - used;
        if entry.len() <= room {
            used += entry.len();
            kept.push(entry.clone());
        } else {
            let prefix = prefix_chars(entry, room);
            let len = prefix.len();
            if len > 0 {
                kept.push(prefix.to_string());
            }
            cut = true;
            break;
        }
    }
    (kept, cut)
}

/// Builds the native log function.
pub fn log_function<'js>(ctx: Ctx<'js>, session: Arc<Session>) -> rquickjs::Result<Function<'js>> {
    Function::new(ctx, move |line: String| {
        session.push_log(line);
    })
}
