//! Opening a viewer, changing its profile and asking for a key frame.

use std::convert::Infallible;
use std::pin::Pin;
use std::sync::{Arc, Mutex as StdMutex};
use std::task::{Context, Poll};

use axum::Json;
use axum::body::Body;
use axum::extract::State;
use axum::http::header::CONTENT_TYPE;
use axum::http::{HeaderValue, StatusCode};
use axum::response::Response;
use futures_util::Stream;
use pasokon_core::{CoreError, ErrorCode};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::super::body::{JsonBody, PathParam, SpaceIdParam};
use super::super::error::ApiError;
use super::super::router::AppState;
use super::super::wire::requests::{Empty, EmptyBody};
use super::super::wire::viewer::{OpenBody, ProfileBody};
use crate::daemon::desktop::viewer::{
    EndWhy, LiveViewer, Session, Shown, ended, open_with_limit, opened, spawn, spawn_agent,
};

pub(crate) async fn open_viewer(
    State(state): State<AppState>,
    SpaceIdParam(id): SpaceIdParam,
    JsonBody(body): JsonBody<OpenBody>,
) -> Result<Response, ApiError> {
    if !body.valid_codecs() {
        return Err(ApiError::invalid());
    }
    let _opening = state.viewers.open_lock().await;
    state.hub.viewer_admit(id).map_err(ApiError::from_core)?;
    let (connection, initial) = open_with_limit(
        Arc::clone(&state.connections),
        id,
        body.profile,
        &body.codecs,
    )
    .await
    .map_err(ApiError::from_core)?;
    let viewer_id = new_viewer_id()?;
    let (frames, frames_rx) = mpsc::channel::<Vec<u8>>(4);
    let (agent_actions, agent_actions_rx) = mpsc::channel::<Shown>(32);
    let (agent_records, agent_records_rx) = mpsc::channel::<Vec<u8>>(16);
    let reason = Arc::new(StdMutex::new(None));
    let (commands, commands_rx) = mpsc::unbounded_channel();
    let caller_gone = CancellationToken::new();
    let replaced = CancellationToken::new();
    let live = LiveViewer::new(
        viewer_id.clone(),
        id,
        commands,
        replaced.clone(),
        agent_actions,
    );
    if let Some(old) = state.viewers.install(live) {
        old.replace();
    }
    spawn_agent(
        Arc::clone(&state.hub),
        id,
        connection.clone(),
        agent_actions_rx,
        agent_records,
        Arc::clone(&state.viewers),
    );
    spawn(Session {
        hub: Arc::clone(&state.hub),
        registry: Arc::clone(&state.viewers),
        space: id,
        viewer_id: viewer_id.clone(),
        profile: body.profile,
        codecs: body.codecs,
        connection,
        initial,
        commands: commands_rx,
        frames,
        reason: Arc::clone(&reason),
        caller_gone: caller_gone.clone(),
        shutdown: state.shutdown.clone(),
        replaced,
    });
    let stream = RecordStream::new(
        opened(&viewer_id),
        agent_records_rx,
        frames_rx,
        reason,
        caller_gone,
    );
    let mut response = Response::new(Body::from_stream(stream));
    *response.status_mut() = StatusCode::OK;
    response.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    Ok(response)
}

pub(crate) async fn set_profile(
    State(state): State<AppState>,
    PathParam(viewer_id): PathParam,
    JsonBody(body): JsonBody<ProfileBody>,
) -> Result<Json<Empty>, ApiError> {
    if !state.viewers.set_profile(&viewer_id, body.profile) {
        return Err(ApiError::viewer_gone());
    }
    Ok(Json(Empty {}))
}

pub(crate) async fn request_key(
    State(state): State<AppState>,
    PathParam(viewer_id): PathParam,
    JsonBody(_body): JsonBody<EmptyBody>,
) -> Result<Json<Empty>, ApiError> {
    if !state.viewers.request_key(&viewer_id) {
        return Err(ApiError::viewer_gone());
    }
    Ok(Json(Empty {}))
}

fn new_viewer_id() -> Result<String, ApiError> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| {
        ApiError::from_core(CoreError::new(
            ErrorCode::BackendFailed,
            "The picture could not open.",
        ))
    })?;
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut id = String::with_capacity(32);
    for byte in bytes {
        id.push(HEX[(byte >> 4) as usize] as char);
        id.push(HEX[(byte & 15) as usize] as char);
    }
    Ok(id)
}

struct RecordStream {
    opened: Option<Vec<u8>>,
    agent: Option<mpsc::Receiver<Vec<u8>>>,
    frames: mpsc::Receiver<Vec<u8>>,
    reason: Arc<StdMutex<Option<EndWhy>>>,
    done: bool,
    caller_gone: CancellationToken,
}

impl RecordStream {
    fn new(
        opened: Vec<u8>,
        agent: mpsc::Receiver<Vec<u8>>,
        frames: mpsc::Receiver<Vec<u8>>,
        reason: Arc<StdMutex<Option<EndWhy>>>,
        caller_gone: CancellationToken,
    ) -> Self {
        Self {
            opened: Some(opened),
            agent: Some(agent),
            frames,
            reason,
            done: false,
            caller_gone,
        }
    }
}

impl Stream for RecordStream {
    type Item = Result<Vec<u8>, Infallible>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
        if let Some(opened) = this.opened.take() {
            return Poll::Ready(Some(Ok(opened)));
        }
        if this.done {
            return Poll::Ready(None);
        }
        if let Some(agent) = this.agent.as_mut() {
            match agent.poll_recv(cx) {
                Poll::Ready(Some(record)) => return Poll::Ready(Some(Ok(record))),
                Poll::Ready(None) => this.agent = None,
                Poll::Pending => {}
            }
        }
        match this.frames.poll_recv(cx) {
            Poll::Ready(Some(frame)) => Poll::Ready(Some(Ok(frame))),
            Poll::Ready(None) => {
                this.done = true;
                this.agent = None;
                let why = this
                    .reason
                    .lock()
                    .ok()
                    .and_then(|guard| *guard)
                    .unwrap_or(EndWhy::StreamFailed);
                Poll::Ready(Some(Ok(ended(why))))
            }
            Poll::Pending => Poll::Pending,
        }
    }
}

impl Drop for RecordStream {
    fn drop(&mut self) {
        self.caller_gone.cancel();
    }
}
