//! Proxying the six allowed viewer calls to a Space's own port.

use std::time::Duration;

use axum::body::Body;
use axum::extract::{OriginalUri, Path, Request, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode};
use axum::response::Response;
use futures_util::StreamExt;

use super::super::router::AppState;
use super::headers::{call_answer, refused};
use super::upstream::{self, Answer};
use crate::daemon::external::{
    OpenMediaRead, Session, close_media_at_once, read_open_media, request_media_id,
    spawn_close_media,
};

const MAX_BODY: usize = 64 * 1024;
const MAX_ANSWER: usize = 1024 * 1024;
const LIMIT: Duration = Duration::from_secs(15);
const ENV_AUTH: &str = "x-cua-env-authorization";
const OPEN_MEDIA: &str = "/cua.env.v1.StreamService/OpenMedia";
const CLOSE_MEDIA: &str = "/cua.env.v1.StreamService/CloseMedia";
const SET_PREFERENCES: &str = "/cua.env.v1.StreamService/SetPreferences";
const REQUEST_KEYFRAME: &str = "/cua.env.v1.StreamService/RequestKeyframe";
const ALLOWED: [&str; 6] = [
    "/cua.env.v1.SystemService/GetCapabilities",
    "/cua.env.v1.StreamService/ListTargets",
    OPEN_MEDIA,
    CLOSE_MEDIA,
    SET_PREFERENCES,
    REQUEST_KEYFRAME,
];
const FORWARD: [&str; 5] = [
    "content-type",
    "accept",
    "x-grpc-web",
    "x-user-agent",
    "grpc-timeout",
];

pub(crate) async fn call(
    State(state): State<AppState>,
    Path((sid, _service, _method)): Path<(String, String, String)>,
    original: OriginalUri,
    request: Request,
) -> Response {
    let external = state.connections.external();
    let Some(session) = external.find_session(&sid) else {
        return refused(StatusCode::UNAUTHORIZED);
    };
    if !session.live() {
        return refused(StatusCode::UNAUTHORIZED);
    }
    if !key_matches(request.headers(), &session) {
        return refused(StatusCode::UNAUTHORIZED);
    }
    let Some(path) = allowed_path(&original, &sid) else {
        return refused(StatusCode::NOT_FOUND);
    };
    let Some(headers) = forward_headers(request.headers(), &session) else {
        return refused(StatusCode::BAD_GATEWAY);
    };
    let Some(_call) = session.begin_call() else {
        return refused(StatusCode::UNAUTHORIZED);
    };
    let body = tokio::select! {
        biased;
        _ = session.cut.cancelled() => return refused(StatusCode::UNAUTHORIZED),
        result = tokio::time::timeout(LIMIT, read_body(request.into_body())) => match result {
            Ok(Ok(body)) => body,
            Ok(Err(ReadError::TooLarge)) => return refused(StatusCode::PAYLOAD_TOO_LARGE),
            Ok(Err(ReadError::Read)) => return refused(StatusCode::BAD_REQUEST),
            Err(_) => return refused(StatusCode::REQUEST_TIMEOUT),
        },
    };
    if is_media_control(path) {
        let Some(media_id) = request_media_id(path, &body) else {
            return refused(StatusCode::NOT_FOUND);
        };
        if media_id.is_empty() || !session.has_media(&media_id) {
            return refused(StatusCode::NOT_FOUND);
        }
        if path == CLOSE_MEDIA {
            session.drop_ticket(&media_id);
        }
    }
    if !session.live() {
        return refused(StatusCode::UNAUTHORIZED);
    }
    let answer = if path == OPEN_MEDIA {
        match upstream::http(
            session.client().endpoint(),
            Method::POST,
            path,
            headers,
            body,
            LIMIT,
            MAX_ANSWER,
        )
        .await
        {
            Ok(answer) => answer,
            Err(()) => {
                return if session.live() {
                    refused(StatusCode::BAD_GATEWAY)
                } else {
                    refused(StatusCode::UNAUTHORIZED)
                };
            }
        }
    } else {
        let send = upstream::http(
            session.client().endpoint(),
            Method::POST,
            path,
            headers,
            body,
            LIMIT,
            MAX_ANSWER,
        );
        tokio::select! {
            biased;
            _ = session.cut.cancelled() => return refused(StatusCode::UNAUTHORIZED),
            result = send => match result {
                Ok(answer) => answer,
                Err(()) => return refused(StatusCode::BAD_GATEWAY),
            },
        }
    };
    if path == OPEN_MEDIA {
        return finish_open_media(&session, answer).await;
    }
    if !session.live() {
        return refused(StatusCode::UNAUTHORIZED);
    }
    call_answer(answer.status, &answer.headers, answer.body)
}

async fn finish_open_media(session: &std::sync::Arc<Session>, answer: Answer) -> Response {
    let read = match read_open_media(&answer.body) {
        Ok(read) => read,
        Err(()) => {
            return if session.live() {
                refused(StatusCode::BAD_GATEWAY)
            } else {
                refused(StatusCode::UNAUTHORIZED)
            };
        }
    };
    let note = match read {
        OpenMediaRead::NoData => {
            if !session.live() {
                return refused(StatusCode::UNAUTHORIZED);
            }
            return call_answer(answer.status, &answer.headers, answer.body);
        }
        OpenMediaRead::Note(note) => note,
    };
    if !session.live() {
        close_media_at_once(session.client(), &note.media_session_id).await;
        return refused(StatusCode::UNAUTHORIZED);
    }
    if let Some(old) = session.add_media(note.media_session_id.clone(), note.ticket) {
        spawn_close_media(session.client().clone(), old);
    }
    if !session.live() {
        if session.remove_media(&note.media_session_id) {
            close_media_at_once(session.client(), &note.media_session_id).await;
        }
        return refused(StatusCode::UNAUTHORIZED);
    }
    call_answer(answer.status, &answer.headers, answer.body)
}

fn is_media_control(path: &str) -> bool {
    path == CLOSE_MEDIA || path == SET_PREFERENCES || path == REQUEST_KEYFRAME
}

fn allowed_path(original: &OriginalUri, sid: &str) -> Option<&'static str> {
    if original.0.query().is_some() {
        return None;
    }
    let prefix = format!("/x/{sid}");
    let rest = original.0.path().strip_prefix(&prefix)?;
    ALLOWED.iter().copied().find(|allowed| *allowed == rest)
}

fn key_matches(headers: &HeaderMap, session: &Session) -> bool {
    let mut values = headers.get_all(ENV_AUTH).iter();
    let Some(value) = values.next() else {
        return false;
    };
    if values.next().is_some() {
        return false;
    }
    let Some(candidate) = value.as_bytes().strip_prefix(b"Bearer ") else {
        return false;
    };
    session.key_matches(candidate)
}

fn forward_headers(
    source: &HeaderMap,
    session: &Session,
) -> Option<Vec<(HeaderName, HeaderValue)>> {
    let mut out = Vec::new();
    for name in FORWARD {
        let header = HeaderName::from_static(name);
        for value in source.get_all(&header) {
            out.push((header.clone(), value.clone()));
        }
    }
    let ticket = HeaderValue::from_str(&format!("Bearer {}", session.cua_ticket())).ok()?;
    out.push((HeaderName::from_static(ENV_AUTH), ticket));
    Some(out)
}

enum ReadError {
    TooLarge,
    Read,
}

async fn read_body(body: Body) -> Result<Vec<u8>, ReadError> {
    let mut stream = body.into_data_stream();
    let mut out = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| ReadError::Read)?;
        if out.len().saturating_add(chunk.len()) > MAX_BODY {
            return Err(ReadError::TooLarge);
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}
