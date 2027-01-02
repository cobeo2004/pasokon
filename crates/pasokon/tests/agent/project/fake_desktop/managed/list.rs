//! Listing managed processes and sending them signals in the fake desktop.

use std::sync::atomic::Ordering;

use super::{Control, process_info};
use super::super::{Inner, http};
use crate::support::grpc_web::field_msg;

pub(crate) fn list(inner: &Inner, payload: &[u8]) -> Vec<u8> {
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
    inner
        .managed
        .event(format!("signal:{}:{signal}", proc.pid));
    if signal == 15 && inner.managed.ignore_term.load(Ordering::SeqCst) {
        return true;
    }
    let _ = proc.control.send(Control::Signal(signal));
    true
}
