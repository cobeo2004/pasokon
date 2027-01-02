//! The fake Space's gRPC-Web endpoints for viewer tickets, media and discovery.

use std::sync::Arc;

use cua_spacesd_client::pb;
use prost::Message as _;
use tokio::net::TcpStream;
use tokio::sync::Notify;

use super::space::{
    OpenMode, OpenRecord, RequestData, SpaceState, ViewerTicketRecord, frame, respond, trailer,
};

const MAX_ANSWER: usize = 1024 * 1024;

pub async fn serve(state: &Arc<SpaceState>, stream: &mut TcpStream, request: &RequestData) {
    if request.path == "/cua.env.v1.SystemService/CreateViewerTicket" {
        let Some(payload) = first_payload(&request.body) else {
            reply_error(state, stream, 3, "bad request").await;
            return;
        };
        let Ok(parsed) = pb::CreateViewerTicketRequest::decode(payload) else {
            reply_error(state, stream, 3, "bad request").await;
            return;
        };
        state.record_ticket_request(ViewerTicketRecord {
            policy: parsed.policy,
            ttl_seconds: parsed.ttl.as_ref().map_or(0, |ttl| ttl.seconds),
            clipboard: parsed.clipboard,
            files_root: parsed.files_root.clone(),
            audio_uplink: parsed.audio_uplink,
            principal_id: parsed.principal.map(|principal| principal.id),
        });
        let marker = state.ticket_marker();
        let number = state.next_number();
        let ticket = format!("{marker}-{number}");
        state.record_ticket(ticket.clone());
        state.bump();
        let response = pb::CreateViewerTicketResponse {
            ticket: ticket.clone(),
            viewer_path: format!("/viewer/#ticket={ticket}"),
            ..Default::default()
        };
        reply(state, stream, vec![response.encode_to_vec()], 0, "").await;
        return;
    }
    if request.path == "/cua.env.v1.StreamService/OpenMedia" {
        let Some(payload) = first_payload(&request.body) else {
            reply_error(state, stream, 3, "bad request").await;
            return;
        };
        let Ok(parsed) = pb::OpenMediaRequest::decode(payload) else {
            reply_error(state, stream, 3, "bad request").await;
            return;
        };
        let number = state.next_number();
        let session_id = format!("media-{number}");
        let ticket = format!("{}-media-{number}", state.ticket_marker());
        let ws_path = format!("/media?ticket={ticket}");
        state.record_open(OpenRecord {
            media_session_id: session_id.clone(),
            ticket: ticket.clone(),
            policy: parsed.policy,
            max_fps: parsed.max_fps,
            max_dimension: parsed.max_dimension,
            codecs: parsed.codecs.clone(),
        });
        state.bump();
        match state.open_mode() {
            OpenMode::Ok => {
                open_reply(state, stream, &session_id, &ticket, &ws_path, parsed.policy).await;
            }
            OpenMode::Hold => {
                let gate = Arc::new(Notify::new());
                state.set_open_hold(Arc::clone(&gate));
                state.bump();
                gate.notified().await;
                open_reply(state, stream, &session_id, &ticket, &ws_path, parsed.policy).await;
            }
            OpenMode::ErrorPlain => {
                reply_error(state, stream, 9, "denied").await;
            }
            OpenMode::Malformed => {
                let headers = vec![(
                    "content-type".to_string(),
                    "application/grpc-web+proto".to_string(),
                )];
                respond(stream, 200, &headers, b"not-a-grpc-frame").await;
            }
            OpenMode::Oversized => {
                let headers = vec![(
                    "content-type".to_string(),
                    "application/grpc-web+proto".to_string(),
                )];
                respond(stream, 200, &headers, &vec![b'x'; MAX_ANSWER + 1]).await;
            }
        }
        return;
    }
    if request.path == "/cua.env.v1.StreamService/CloseMedia" {
        let Some(payload) = first_payload(&request.body) else {
            reply_error(state, stream, 3, "bad request").await;
            return;
        };
        let Ok(parsed) = pb::CloseMediaRequest::decode(payload) else {
            reply_error(state, stream, 3, "bad request").await;
            return;
        };
        state.record_close(parsed.media_session_id);
        state.bump();
        if let Some(code) = state.take_close_error() {
            reply_error(state, stream, code, "close failed").await;
            return;
        }
        if let Some(gate) = state.take_close_hold() {
            gate.notified().await;
        }
        reply(state, stream, vec![Vec::new()], 0, "").await;
        return;
    }
    if request.path == "/cua.env.v1.StreamService/SetPreferences"
        || request.path == "/cua.env.v1.StreamService/RequestKeyframe"
    {
        reply(state, stream, vec![Vec::new()], 0, "").await;
        return;
    }
    if request.path == "/cua.env.v1.SystemService/GetCapabilities" {
        let data = pb::GetCapabilitiesResponse::default().encode_to_vec();
        reply(state, stream, vec![data], 0, "").await;
        return;
    }
    if request.path == "/cua.env.v1.StreamService/ListTargets" {
        let data = pb::ListTargetsResponse::default().encode_to_vec();
        reply(state, stream, vec![data], 0, "").await;
        return;
    }
    respond(stream, 404, &[], b"").await;
}

async fn open_reply(
    state: &Arc<SpaceState>,
    stream: &mut TcpStream,
    session_id: &str,
    ticket: &str,
    ws_path: &str,
    policy: i32,
) {
    let response = pb::OpenMediaResponse {
        media_session_id: session_id.to_string(),
        ticket: ticket.to_string(),
        ws_path: ws_path.to_string(),
        policy,
        ..Default::default()
    };
    reply(state, stream, vec![response.encode_to_vec()], 0, "").await;
}

async fn reply(
    state: &Arc<SpaceState>,
    stream: &mut TcpStream,
    messages: Vec<Vec<u8>>,
    status: i32,
    message: &str,
) {
    let mut body = Vec::new();
    for data in messages {
        body.extend_from_slice(&frame(&data, 0));
    }
    body.extend_from_slice(&trailer(status, message));
    let mut headers = vec![(
        "content-type".to_string(),
        "application/grpc-web+proto".to_string(),
    )];
    if state.extra_headers() {
        headers.push(("set-cookie".to_string(), "leaked=1; Path=/".to_string()));
        headers.push(("x-extra".to_string(), "SECRET-HEADER".to_string()));
        headers.push(("grpc-status".to_string(), "0".to_string()));
        headers.push(("grpc-message".to_string(), "OK-MESSAGE".to_string()));
    }
    let status_code = state.status_override().unwrap_or(200);
    respond(stream, status_code, &headers, &body).await;
}

async fn reply_error(state: &Arc<SpaceState>, stream: &mut TcpStream, status: i32, message: &str) {
    reply(state, stream, Vec::new(), status, message).await;
}

fn first_payload(body: &[u8]) -> Option<&[u8]> {
    if body.len() < 5 || body[0] & 0x81 != 0 {
        return None;
    }
    let len = u32::from_be_bytes([body[1], body[2], body[3], body[4]]) as usize;
    let end = 5usize.checked_add(len)?;
    if body.len() < end {
        return None;
    }
    Some(&body[5..end])
}
