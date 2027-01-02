//! Listing managed processes and sending them signals in the fake desktop.

use std::sync::atomic::Ordering;

use super::super::{HoldWhen, Inner, http};
use super::{Control, process_info};
use crate::support::grpc_web::field_msg;

/// The list after the wanted delay, or nothing when this request shall fail.
pub(crate) async fn list_after_wait(inner: &Inner, payload: &[u8]) -> Option<Vec<u8>> {
    let delay = inner.managed.list_delay_ms.load(Ordering::SeqCst);
    tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
    let failing = &inner.managed.list_failures;
    let left = failing.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1));
    if left.is_ok() {
        return None;
    }
    let response = list(inner, payload);
    if let Some(hold) = inner.take_hold(&HoldWhen::List) {
        hold.entered.send_replace(true);
        let mut released = hold.released.clone();
        super::super::wait_flag(&mut released).await;
    }
    Some(response)
}

fn list(inner: &Inner, payload: &[u8]) -> Vec<u8> {
    let fields = http::parse_fields(payload);
    let include_exited = http::value_varint(&fields, 1).unwrap_or(0) != 0;
    let prefix = http::value_str(&fields, 2).unwrap_or_default();
    let mut response = Vec::new();
    if inner.managed.wrong_list_tag.load(Ordering::SeqCst) {
        let mut info = Vec::new();
        crate::support::grpc_web::field_varint(&mut info, 1, 999_999);
        crate::support::grpc_web::field_bytes(&mut info, 2, b"some-other-tag");
        crate::support::grpc_web::field_varint(&mut info, 5, 1);
        field_msg(&mut response, 1, &info);
        return response;
    }
    for proc in inner.managed.all() {
        if !prefix.is_empty() && !proc.tag.starts_with(&prefix) {
            continue;
        }
        let state = proc.lock();
        if !include_exited && !state.running {
            continue;
        }
        let info = process_info(&proc, &state);
        field_msg(&mut response, 1, &info);
    }
    response
}

pub(crate) fn signal(inner: &Inner, payload: &[u8]) -> bool {
    let fields = http::parse_fields(payload);
    let Some(selector) = http::value_bytes(&fields, 1) else {
        return false;
    };
    let selector = http::parse_fields(selector);
    let Some(proc) = inner.managed.find(&selector) else {
        return false;
    };
    let signal = http::value_varint(&fields, 2).unwrap_or(9) as i32;
    inner.managed.event(format!("signal:{}:{signal}", proc.pid));
    if signal == 15 && inner.managed.ignore_term.load(Ordering::SeqCst) {
        return true;
    }
    let _ = proc.control.send(Control::Signal(signal));
    true
}
