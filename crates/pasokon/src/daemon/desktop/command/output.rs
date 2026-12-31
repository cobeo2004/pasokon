//! Bounded capture of one command output stream.

use std::collections::VecDeque;

pub(crate) struct Captured {
    head: Vec<u8>,
    tail: VecDeque<u8>,
    total: u64,
    keep: usize,
}

impl Captured {
    pub(crate) fn new(keep: usize) -> Self {
        Self {
            head: Vec::new(),
            tail: VecDeque::new(),
            total: 0,
            keep,
        }
    }

    pub(crate) fn total(&self) -> u64 {
        self.total
    }

    pub(crate) fn push(&mut self, data: &[u8]) {
        self.total = self.total.saturating_add(data.len() as u64);
        let mut rest = data;
        let room = self.keep.saturating_sub(self.head.len());
        if room > 0 {
            let take = room.min(rest.len());
            self.head.extend_from_slice(&rest[..take]);
            rest = &rest[take..];
        }
        if !rest.is_empty() {
            self.tail.extend(rest);
            let excess = self.tail.len().saturating_sub(self.keep);
            if excess > 0 {
                self.tail.drain(..excess);
            }
        }
    }

    pub(crate) fn finish(self) -> (String, bool) {
        let kept = self.head.len().saturating_add(self.tail.len()) as u64;
        let omitted = self.total.saturating_sub(kept);
        if omitted == 0 {
            let mut all = self.head;
            all.extend(self.tail);
            return (String::from_utf8_lossy(&all).into_owned(), false);
        }
        let head = trim_head(&self.head);
        let tail_bytes: Vec<u8> = self.tail.into_iter().collect();
        let tail = trim_tail(&tail_bytes);
        let missing = self
            .total
            .saturating_sub(head.len() as u64 + tail.len() as u64);
        let mut out = String::from_utf8_lossy(head).into_owned();
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&format!("[... {missing} bytes left out ...]"));
        out.push('\n');
        out.push_str(&String::from_utf8_lossy(tail));
        (out, true)
    }
}

fn trim_head(bytes: &[u8]) -> &[u8] {
    let len = bytes.len();
    let mut start = len;
    while start > 0 && len - start < 4 {
        start -= 1;
        let byte = bytes[start];
        if byte & 0xC0 == 0x80 {
            continue;
        }
        let need = match byte {
            0x00..=0x7F => 1,
            0xC2..=0xDF => 2,
            0xE0..=0xEF => 3,
            0xF0..=0xF4 => 4,
            _ => return bytes,
        };
        if len - start < need {
            return &bytes[..start];
        }
        return bytes;
    }
    bytes
}

fn trim_tail(bytes: &[u8]) -> &[u8] {
    let mut start = 0;
    while start < bytes.len() && start < 3 && bytes[start] & 0xC0 == 0x80 {
        start += 1;
    }
    &bytes[start..]
}
