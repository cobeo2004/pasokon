//! The `/x/{sid}/media` WebSocket: ticket check, handshake and raw byte copy.

use std::sync::Arc;
use std::time::Duration;

use axum::extract::{Path, Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use hyper::upgrade::OnUpgrade;
use hyper_util::rt::TokioIo;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio_util::sync::CancellationToken;

use super::super::router::AppState;
use super::headers::{is_websocket, refused, upgrade_response, ws_request_headers};
use super::upstream;
use crate::daemon::external::{Session, SocketGuard, spawn_close_left_media};

const HANDSHAKE: Duration = Duration::from_secs(10);
const WRITE_STALL: Duration = Duration::from_secs(30);
const COPY_BYTES: usize = 64 * 1024;

pub(crate) async fn connect(
    State(state): State<AppState>,
    Path(sid): Path<String>,
    mut request: Request,
) -> Response {
    let external = state.connections.external();
    let Some(session) = external.find_session(&sid) else {
        return refused(StatusCode::UNAUTHORIZED);
    };
    if !session.live() {
        return refused(StatusCode::UNAUTHORIZED);
    }
    let Some(ticket) = ticket_from_query(request.uri().query()) else {
        return refused(StatusCode::UNAUTHORIZED);
    };
    let Some(media_id) = session.media_of_ticket(&ticket) else {
        return refused(StatusCode::UNAUTHORIZED);
    };
    if !is_websocket(request.headers()) {
        return refused(StatusCode::BAD_REQUEST);
    }
    let Some(slot) = session.begin_socket() else {
        return refused(StatusCode::TOO_MANY_REQUESTS);
    };
    let left = LeftMedia {
        session: Arc::clone(&session),
        id: media_id,
    };
    if !session.live() {
        return refused(StatusCode::UNAUTHORIZED);
    }
    let ws_headers = ws_request_headers(request.headers());
    let path = format!("/media?ticket={ticket}");
    let handshake = upstream::websocket(session.client().endpoint(), &path, ws_headers, HANDSHAKE);
    let answer = tokio::select! {
        biased;
        _ = session.cut.cancelled() => return refused(StatusCode::UNAUTHORIZED),
        result = handshake => match result {
            Ok(answer) => answer,
            Err(()) => {
                return if session.live() {
                    refused(StatusCode::BAD_GATEWAY)
                } else {
                    refused(StatusCode::UNAUTHORIZED)
                };
            }
        },
    };
    if answer.status != StatusCode::SWITCHING_PROTOCOLS {
        return refused(StatusCode::BAD_GATEWAY);
    }
    let Some(upstream_io) = answer.io else {
        return refused(StatusCode::BAD_GATEWAY);
    };
    if !session.live() {
        drop(upstream_io);
        return refused(StatusCode::UNAUTHORIZED);
    }
    let Some(browser_upgrade) = request.extensions_mut().remove::<OnUpgrade>() else {
        return refused(StatusCode::BAD_REQUEST);
    };
    let response = upgrade_response(answer.status, &answer.headers);
    tokio::spawn(async move {
        splice(browser_upgrade, upstream_io, session, slot).await;
        drop(left);
    });
    response
}

/// Closes a media session when its socket ends or never opens: Cua's page opens a
/// new one each time, and a left one keeps encoding.
struct LeftMedia {
    session: Arc<Session>,
    id: String,
}

impl Drop for LeftMedia {
    fn drop(&mut self) {
        // A session that has ended closes its own media.
        if self.session.live() {
            spawn_close_left_media(Arc::clone(&self.session), std::mem::take(&mut self.id));
        }
    }
}

async fn splice(
    browser_upgrade: OnUpgrade,
    upstream: TokioIo<hyper::upgrade::Upgraded>,
    session: Arc<Session>,
    _slot: SocketGuard,
) {
    let browser = match tokio::time::timeout(HANDSHAKE, browser_upgrade).await {
        Ok(Ok(upgraded)) => TokioIo::new(upgraded),
        _ => return,
    };
    let (browser_read, browser_write) = tokio::io::split(browser);
    let (space_read, space_write) = tokio::io::split(upstream);
    let stop = session.cut.child_token();
    let up = tokio::spawn(copy(browser_read, space_write, stop.clone()));
    let down = tokio::spawn(copy(space_read, browser_write, stop));
    let _ = tokio::join!(up, down);
}

async fn copy<R, W>(mut from: R, mut to: W, stop: CancellationToken)
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let mut buffer = vec![0u8; COPY_BYTES];
    loop {
        if stop.is_cancelled() {
            return;
        }
        let read = tokio::select! {
            biased;
            _ = stop.cancelled() => return,
            result = from.read(&mut buffer) => result,
        };
        let count = match read {
            Ok(0) | Err(_) => {
                stop.cancel();
                return;
            }
            Ok(count) => count,
        };
        let mut rest = &buffer[..count];
        while !rest.is_empty() {
            if stop.is_cancelled() {
                return;
            }
            let write = tokio::select! {
                biased;
                _ = stop.cancelled() => return,
                result = tokio::time::timeout(WRITE_STALL, to.write(rest)) => result,
            };
            let written = match write {
                Ok(Ok(0)) | Ok(Err(_)) | Err(_) => {
                    stop.cancel();
                    return;
                }
                Ok(Ok(written)) => written,
            };
            rest = &rest[written..];
        }
    }
}

fn ticket_from_query(query: Option<&str>) -> Option<String> {
    let query = query?;
    let mut ticket = None;
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=')?;
        if key != "ticket" || ticket.is_some() || value.is_empty() {
            return None;
        }
        ticket = Some(value.to_string());
    }
    ticket
}
