//! The fake spacesd gRPC-Web handler.
#![allow(dead_code)]

use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::decode;
use super::input_decode;
use super::state::{OpenMode, ShotReply, State};
use crate::support::grpc_web::{Reply, field_bytes, field_varint};

pub(crate) fn handle(path: &str, payload: &[u8], state: &State) -> Reply {
    if path.ends_with("/OpenMedia") {
        let request = decode::decode_open(payload);
        state.opens.lock().unwrap().push(request.clone());
        state.bump();
        return match *state.open_mode.lock().unwrap() {
            OpenMode::Ok => {
                let session = state.next_session.fetch_add(1, Ordering::SeqCst);
                let session_id = format!("media-{session}");
                let marker = state.ticket_marker.lock().unwrap().clone();
                let ticket = format!("{marker}-{session}");
                let ws_path = format!("/media?ticket={ticket}");
                let response =
                    decode::encode_open_response(&session_id, &ticket, &ws_path, request.max_fps);
                Reply::ok(vec![response])
            }
            OpenMode::Hold => Reply::hold(Vec::new()),
            OpenMode::Error(code) => Reply::error(code),
        };
    }
    if path.ends_with("/RequestKeyframe") {
        let session = decode::decode_session_request(payload);
        state.keyframes.lock().unwrap().push(session);
        state.bump();
        return Reply::ok(vec![Vec::new()]);
    }
    if path.ends_with("/CloseMedia") {
        let session = decode::decode_session_request(payload);
        state.closes.lock().unwrap().push(session);
        state.bump();
        return Reply::ok(vec![Vec::new()]);
    }
    if path.ends_with("/Screenshot") {
        let request = decode::decode_shot(payload);
        state.screenshots.lock().unwrap().push(request.clone());
        state.bump();
        let handler = Arc::clone(&state.shot.lock().unwrap());
        return match handler(&request) {
            ShotReply::Ok {
                bytes,
                width,
                height,
            } => Reply::ok(vec![decode::encode_shot_response(&bytes, width, height)]),
            ShotReply::Error(code) => Reply::error(code),
            ShotReply::Hold => Reply::hold(Vec::new()),
        };
    }
    if path.ends_with("/GetClipboard") {
        let content = state.clipboard_value.lock().unwrap().clone();
        let delayed = state.clipboard_delay_get.lock().unwrap().take();
        *state.clipboard_gets.lock().unwrap() += 1;
        state.bump();
        let response = super::clipboard::encode_get_response(content.as_deref());
        if let Some(gate) = delayed {
            return Reply::delayed(gate, vec![response]);
        }
        return Reply::ok(vec![response]);
    }
    if path.ends_with("/SetClipboard") {
        let text = super::clipboard::decode_set_request(payload);
        state.clipboard_sets.lock().unwrap().push(text.clone());
        *state.clipboard_value.lock().unwrap() = Some(text);
        let delayed = state.clipboard_delay_set.lock().unwrap().take();
        state.bump();
        let response = super::clipboard::encode_set_response(1);
        if let Some(gate) = delayed {
            return Reply::delayed(gate, vec![response]);
        }
        return Reply::ok(vec![response]);
    }
    if path.ends_with("/ListDisplays") {
        *state.display_reads.lock().unwrap() += 1;
        state.bump();
        if let Some(code) = state.display_fail.lock().unwrap().take() {
            return Reply::error(code);
        }
        let (width, height) = *state.display_size.lock().unwrap();
        let delayed = state.display_delay.lock().unwrap().take();
        if let Some(gate) = delayed {
            return Reply::delayed(gate, vec![decode::encode_displays(width, height)]);
        }
        return Reply::ok(vec![decode::encode_displays(width, height)]);
    }
    if path.ends_with("/Pointer") {
        let call = input_decode::decode_pointer(payload);
        let count = {
            let mut pointers = state.pointers.lock().unwrap();
            pointers.push(call);
            pointers.len()
        };
        state.bump();
        if *state.hold_pointer_at.lock().unwrap() == Some(count) {
            return Reply::hold(Vec::new());
        }
        let delayed = {
            let mut delay = state.delay_pointer.lock().unwrap();
            if delay.as_ref().is_some_and(|(at, _)| *at == count) {
                delay.take().map(|(_, gate)| gate)
            } else {
                None
            }
        };
        if let Some(gate) = delayed {
            return Reply::delayed(gate, vec![Vec::new()]);
        }
        if let Some(code) = state.pointer_fail.lock().unwrap().take() {
            return Reply::error(code);
        }
        return Reply::ok(vec![Vec::new()]);
    }
    if path.ends_with("/Keyboard") {
        let call = input_decode::decode_keyboard(payload);
        let refused = state
            .refused_key
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|key| call.uses(key));
        let count = {
            let mut keyboards = state.keyboards.lock().unwrap();
            keyboards.push(call);
            keyboards.len()
        };
        state.bump();
        if refused {
            return Reply::with_details(9, delivery_failed_status());
        }
        if std::mem::take(&mut *state.fail_keyboard_delivery.lock().unwrap()) {
            return Reply::with_details(9, delivery_failed_status());
        }
        if *state.hold_keyboard_at.lock().unwrap() == Some(count) {
            return Reply::hold(Vec::new());
        }
        let delayed = {
            let mut delay = state.delay_keyboard.lock().unwrap();
            if delay.as_ref().is_some_and(|(at, _)| *at == count) {
                delay.take().map(|(_, gate)| gate)
            } else {
                None
            }
        };
        if let Some(gate) = delayed {
            return Reply::delayed(gate, vec![Vec::new()]);
        }
        let fail_at = {
            let mut fail = state.fail_keyboard_at.lock().unwrap();
            if fail.is_some_and(|(at, _)| at == count) {
                fail.take().map(|(_, code)| code)
            } else {
                None
            }
        };
        if let Some(code) = fail_at {
            return Reply::error(code);
        }
        if let Some(code) = state.keyboard_fail.lock().unwrap().take() {
            return Reply::error(code);
        }
        return Reply::ok(vec![Vec::new()]);
    }
    if path.ends_with("/StartProcess") {
        let answer = state
            .process_answers
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_default();
        let mut events = vec![start_event(4242)];
        if !answer.is_empty() {
            events.push(data_event(0, &answer));
        }
        events.push(end_event(Some(0)));
        state.bump();
        return Reply::ok(events);
    }
    if path.ends_with("/SendInput")
        || path.ends_with("/CloseStdin")
        || path.ends_with("/SignalProcess")
        || path.ends_with("/KillProcess")
    {
        return Reply::ok(vec![Vec::new()]);
    }
    Reply::error(12)
}

fn start_event(pid: u32) -> Vec<u8> {
    use crate::support::grpc_web::{field_msg, field_varint};
    let mut start = Vec::new();
    field_varint(&mut start, 1, u64::from(pid));
    let mut event = Vec::new();
    field_msg(&mut event, 1, &start);
    let mut response = Vec::new();
    field_msg(&mut response, 1, &event);
    response
}

fn data_event(offset: u64, stdout: &[u8]) -> Vec<u8> {
    use crate::support::grpc_web::{field_bytes, field_msg, field_varint};
    let mut data = Vec::new();
    field_varint(&mut data, 1, offset);
    field_bytes(&mut data, 2, stdout);
    let mut event = Vec::new();
    field_msg(&mut event, 2, &data);
    let mut response = Vec::new();
    field_msg(&mut response, 1, &event);
    response
}

fn end_event(code: Option<i32>) -> Vec<u8> {
    use crate::support::grpc_web::{field_msg, field_varint};
    let mut end = Vec::new();
    if let Some(code) = code {
        field_varint(&mut end, 1, code as u64);
    }
    let mut event = Vec::new();
    field_msg(&mut event, 3, &end);
    let mut response = Vec::new();
    field_msg(&mut response, 1, &event);
    response
}

fn delivery_failed_status() -> Vec<u8> {
    let mut error_info = Vec::new();
    field_varint(&mut error_info, 1, 9);
    field_bytes(&mut error_info, 2, b"no key for that character");
    let mut any = Vec::new();
    field_bytes(&mut any, 1, b"type.googleapis.com/cua.env.v1.ErrorInfo");
    field_bytes(&mut any, 2, &error_info);
    let mut status = Vec::new();
    field_varint(&mut status, 1, 9);
    field_bytes(&mut status, 2, b"no key for that character");
    field_bytes(&mut status, 3, &any);
    status
}
