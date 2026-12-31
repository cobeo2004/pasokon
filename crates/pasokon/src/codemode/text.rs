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
        let cost = line_cost(&line);
        if cost <= room {
            self.bytes += cost;
            self.entries.push(line);
            return;
        }
        if let Some(prefix) = fit_log_prefix(&line, room) {
            let cost = line_cost(prefix);
            if cost <= room {
                self.bytes += cost;
                self.entries.push(prefix.to_string());
            }
        }
        self.cut = true;
    }

    /// The lines kept so far.
    pub fn entries(&self) -> &[String] {
        &self.entries
    }
}

/// What a script returned.
pub enum ScriptValue {
    /// A result we parsed.
    Json(Value),
    /// JSON text over the text limit with too many values to parse; it is always cut.
    Long(String),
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
pub fn cap(result: Option<ScriptValue>, logs: &Logs) -> Capped {
    let log_bytes: usize = logs.entries.iter().map(|line| line_cost(line)).sum();
    let reserved = log_bytes.min(LOGS_GUARANTEE);
    let mut truncated = logs.cut;
    let (result, result_len) = match result {
        None => (None, 0usize),
        Some(result) => {
            let (value, original) = match result {
                ScriptValue::Json(value) => {
                    let text = serde_json::to_string(&value).unwrap_or_else(|_| "null".to_string());
                    (Some(value), text)
                }
                ScriptValue::Long(text) => (None, text),
            };
            let budget = TEXT_BYTES.saturating_sub(reserved);
            if value.is_some() && original.len() <= budget {
                let len = original.len();
                (value, len)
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

/// Clips text to at most `max` characters.
pub fn clip_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    text.chars().take(max).collect()
}

fn json_char_cost(ch: char) -> usize {
    match ch {
        '"' | '\\' => 2,
        '\u{08}' | '\u{0c}' | '\n' | '\r' | '\t' => 2,
        ch if (ch as u32) < 0x20 => 6,
        ch => ch.len_utf8(),
    }
}

fn json_string_cost(text: &str) -> usize {
    2 + text.chars().map(json_char_cost).sum::<usize>()
}

fn line_cost(line: &str) -> usize {
    json_string_cost(line).saturating_add(1)
}

fn fit_log_prefix(line: &str, room: usize) -> Option<&str> {
    if room < 3 {
        return None;
    }
    if line.is_empty() {
        return Some("");
    }
    let budget = room - 3;
    let mut used = 0usize;
    let mut end = 0usize;
    for (index, ch) in line.char_indices() {
        let cost = json_char_cost(ch);
        if used.saturating_add(cost) > budget {
            break;
        }
        used += cost;
        end = index + ch.len_utf8();
    }
    if end == 0 { None } else { Some(&line[..end]) }
}

fn fit_json_string(text: &str, budget: usize) -> &str {
    if budget < 2 {
        return "";
    }
    let mut used = 2usize;
    let mut end = 0usize;
    for (index, ch) in text.char_indices() {
        let cost = json_char_cost(ch);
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
        let cost = line_cost(entry);
        if cost <= room {
            used += cost;
            kept.push(entry.clone());
            continue;
        }
        if let Some(prefix) = fit_log_prefix(entry, room) {
            let cost = line_cost(prefix);
            if cost <= room {
                kept.push(prefix.to_string());
            }
        }
        cut = true;
        break;
    }
    (kept, cut)
}

/// Builds the native log function.
pub fn log_function<'js>(ctx: Ctx<'js>, session: Arc<Session>) -> rquickjs::Result<Function<'js>> {
    Function::new(
        ctx,
        move |line: rquickjs::String<'js>| -> rquickjs::Result<()> {
            session.push_log(line.to_string_lossy()?);
            Ok(())
        },
    )
}
