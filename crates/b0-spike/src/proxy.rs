use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use axum::Router;
use axum::body::Body;
use axum::extract::ws::{Message as WsMsg, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Request, State};
use axum::http::{StatusCode, Uri, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{any, get};
use futures_util::{SinkExt, StreamExt};
use tokio::sync::broadcast;

use crate::common::http_request;

#[derive(Clone)]
pub struct ProxyState {
    pub upstream: String,
    pub nonce: String,
    pub cut: Arc<AtomicBool>,
    pub cut_tx: broadcast::Sender<()>,
}

pub struct ProxyServer {
    pub addr: String,
    pub state: ProxyState,
    shutdown: Arc<tokio::sync::Notify>,
    task: tokio::task::JoinHandle<()>,
}

impl ProxyServer {
    pub async fn start(
        upstream: String,
        nonce: String,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let (cut_tx, _) = broadcast::channel(8);
        let state = ProxyState {
            upstream,
            nonce: nonce.clone(),
            cut: Arc::new(AtomicBool::new(false)),
            cut_tx,
        };
        let app = Router::new()
            .route("/x/{nonce}", get(root_redirect))
            .route("/x/{nonce}/", get(slash_redirect))
            .route("/x/{nonce}/media", get(media_ws))
            .route("/x/{nonce}/{*rest}", any(proxy_http))
            .with_state(state.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?.to_string();
        let shutdown = Arc::new(tokio::sync::Notify::new());
        let shutdown2 = shutdown.clone();
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(async move { shutdown2.notified().await })
                .await;
        });
        Ok(Self {
            addr,
            state,
            shutdown,
            task,
        })
    }

    /// Close the proxy listener, all upstream WebSocket connections and refuse
    /// further calls, like the daemon cutting a viewer off on hand-back.
    pub fn cut(&self) {
        self.state.cut.store(true, Ordering::SeqCst);
        let _ = self.state.cut_tx.send(());
        self.shutdown.notify_waiters();
    }

    pub fn abort(self) {
        self.task.abort();
    }
}

async fn root_redirect(State(state): State<ProxyState>, Path(nonce): Path<String>) -> Response {
    if nonce != state.nonce {
        return StatusCode::NOT_FOUND.into_response();
    }
    Redirect::to(&format!("/x/{}/viewer/", state.nonce)).into_response()
}

async fn slash_redirect(State(state): State<ProxyState>, Path(nonce): Path<String>) -> Response {
    if nonce != state.nonce {
        return StatusCode::NOT_FOUND.into_response();
    }
    Redirect::to(&format!("/x/{}/viewer/", state.nonce)).into_response()
}

async fn proxy_http(
    State(state): State<ProxyState>,
    Path((nonce, rest)): Path<(String, String)>,
    req: Request,
) -> Response {
    if nonce != state.nonce {
        return StatusCode::NOT_FOUND.into_response();
    }
    if state.cut.load(Ordering::SeqCst) {
        return (StatusCode::SERVICE_UNAVAILABLE, "viewer proxy closed").into_response();
    }
    let (parts, body) = req.into_parts();
    let Ok(bytes) = axum::body::to_bytes(body, 64 * 1024 * 1024).await else {
        return (StatusCode::BAD_REQUEST, "body too large").into_response();
    };
    let query = parts
        .uri
        .query()
        .map(|q| format!("?{q}"))
        .unwrap_or_default();
    let upstream_path = format!("/{rest}{query}");
    let method = parts.method.as_str();
    let mut headers: Vec<(String, String)> = Vec::new();
    for (name, value) in &parts.headers {
        let n = name.as_str().to_ascii_lowercase();
        if matches!(
            n.as_str(),
            "host"
                | "connection"
                | "content-length"
                | "transfer-encoding"
                | "accept-encoding"
                | "keep-alive"
                | "upgrade"
                | "proxy-connection"
        ) || n.starts_with("sec-websocket-")
        {
            continue;
        }
        if let Ok(v) = value.to_str() {
            headers.push((n, v.to_string()));
        }
    }
    let refs: Vec<(&str, &str)> = headers
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    match http_request(&state.upstream, method, &upstream_path, &refs, &bytes).await {
        Ok(resp) => {
            let status = StatusCode::from_u16(resp.status).unwrap_or(StatusCode::BAD_GATEWAY);
            let mut builder = Response::builder().status(status);
            for (k, v) in &resp.headers {
                let n = k.to_ascii_lowercase();
                if matches!(
                    n.as_str(),
                    "transfer-encoding" | "connection" | "content-length" | "keep-alive"
                ) {
                    continue;
                }
                if let (Ok(hn), Ok(hv)) = (
                    header::HeaderName::from_bytes(k.as_bytes()),
                    header::HeaderValue::from_str(v),
                ) {
                    builder = builder.header(hn, hv);
                }
            }
            builder = builder.header(header::CONTENT_LENGTH, resp.body.len());
            builder
                .body(Body::from(resp.body))
                .unwrap_or_else(|_| StatusCode::BAD_GATEWAY.into_response())
        }
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            format!("upstream request failed: {e}"),
        )
            .into_response(),
    }
}

async fn media_ws(
    State(state): State<ProxyState>,
    Path(nonce): Path<String>,
    uri: Uri,
    ws: WebSocketUpgrade,
) -> Response {
    if nonce != state.nonce {
        return StatusCode::NOT_FOUND.into_response();
    }
    if state.cut.load(Ordering::SeqCst) {
        return (StatusCode::SERVICE_UNAVAILABLE, "viewer proxy closed").into_response();
    }
    let query = uri.query().map(|q| format!("?{q}")).unwrap_or_default();
    let path = format!("/media{query}");
    let url = format!("ws://{}{path}", state.upstream);
    let upstream = match tokio_tungstenite::connect_async(url).await {
        Ok((s, _)) => s,
        Err(e) => {
            return (
                StatusCode::BAD_GATEWAY,
                format!("upstream websocket failed: {e}"),
            )
                .into_response();
        }
    };
    let mut cut_rx = state.cut_tx.subscribe();
    ws.on_upgrade(move |client| async move {
        pump(client, upstream, &mut cut_rx).await;
    })
    .into_response()
}

fn client_from_upstream(msg: tokio_tungstenite::tungstenite::Message) -> Option<WsMsg> {
    use tokio_tungstenite::tungstenite::Message as M;
    match msg {
        M::Text(t) => Some(WsMsg::Text(t.to_string().into())),
        M::Binary(b) => Some(WsMsg::Binary(b.to_vec().into())),
        M::Ping(p) => Some(WsMsg::Ping(p.to_vec().into())),
        M::Pong(p) => Some(WsMsg::Pong(p.to_vec().into())),
        M::Close(_) => Some(WsMsg::Close(None)),
        M::Frame(_) => None,
    }
}

fn upstream_from_client(msg: WsMsg) -> Option<tokio_tungstenite::tungstenite::Message> {
    use tokio_tungstenite::tungstenite::Message as M;
    match msg {
        WsMsg::Text(t) => Some(M::Text(t.to_string().into())),
        WsMsg::Binary(b) => Some(M::Binary(b.to_vec().into())),
        WsMsg::Ping(p) => Some(M::Ping(p.to_vec().into())),
        WsMsg::Pong(p) => Some(M::Pong(p.to_vec().into())),
        WsMsg::Close(_) => Some(M::Close(None)),
    }
}

async fn pump(
    mut client: WebSocket,
    mut upstream: tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
    cut_rx: &mut broadcast::Receiver<()>,
) {
    let mut client_open = true;
    let mut upstream_open = true;
    loop {
        tokio::select! {
            _ = cut_rx.recv() => {
                let _ = client.close().await;
                let _ = upstream.close(None).await;
                break;
            }
            msg = client.next(), if client_open => {
                match msg {
                    Some(Ok(m)) => {
                        if let Some(out) = upstream_from_client(m)
                            && upstream.send(out).await.is_err()
                        {
                            break;
                        }
                    }
                    Some(Err(_)) | None => {
                        client_open = false;
                        if !upstream_open {
                            break;
                        }
                    }
                }
            }
            msg = upstream.next(), if upstream_open => {
                match msg {
                    Some(Ok(m)) => {
                        if let Some(out) = client_from_upstream(m)
                            && client.send(out).await.is_err()
                        {
                            break;
                        }
                    }
                    Some(Err(_)) | None => {
                        upstream_open = false;
                        if !client_open {
                            break;
                        }
                    }
                }
            }
        }
    }
    drop(client);
    drop(upstream);
}
