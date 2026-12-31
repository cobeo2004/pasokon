//! One POST on one loopback connection.

use std::fmt;
use std::net::SocketAddr;
use std::time::Duration;

use http_body_util::{BodyExt, Full};
use hyper::body::{Bytes, Incoming};
use hyper::header::{AUTHORIZATION, CONTENT_TYPE, HOST};
use hyper::{Request, StatusCode};
use hyper_util::rt::TokioIo;
use tokio::net::TcpStream;
use tokio::time::timeout;

const CONNECT_LIMIT: Duration = Duration::from_secs(5);
const MAX_ANSWER_BYTES: usize = 32 * 1024 * 1024;

/// How far one request got.
pub enum HttpOutcome {
    /// The TCP connection or HTTP handshake did not start.
    NotConnected,
    /// The connection ended after the request started to go out.
    Lost,
    /// The time limit passed before a whole answer arrived.
    TimedOut,
    /// The answer was larger than 32 MiB.
    TooLarge,
    /// A complete HTTP answer.
    Response {
        /// The HTTP status code.
        status: u16,
        /// The answer body bytes.
        body: Vec<u8>,
    },
}

impl fmt::Debug for HttpOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotConnected => f.write_str("NotConnected"),
            Self::Lost => f.write_str("Lost"),
            Self::TimedOut => f.write_str("TimedOut"),
            Self::TooLarge => f.write_str("TooLarge"),
            Self::Response { status, body } => f
                .debug_struct("Response")
                .field("status", status)
                .field("bytes", &body.len())
                .finish(),
        }
    }
}

/// Sends one tool request and reports how far it got.
pub async fn send(port: u16, name: &str, token: &str, body: &[u8], limit: Duration) -> HttpOutcome {
    let Some(request) = build_request(port, name, token, body) else {
        return HttpOutcome::NotConnected;
    };
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let stream = match timeout(CONNECT_LIMIT, TcpStream::connect(address)).await {
        Ok(Ok(stream)) => stream,
        _ => return HttpOutcome::NotConnected,
    };
    match timeout(limit, exchange(stream, request)).await {
        Ok(outcome) => outcome,
        Err(_) => HttpOutcome::TimedOut,
    }
}

fn build_request(port: u16, name: &str, token: &str, body: &[u8]) -> Option<Request<Full<Bytes>>> {
    let authorization = format!("Bearer {token}");
    let host = format!("127.0.0.1:{port}");
    Request::builder()
        .method("POST")
        .uri(format!("/v1/agent/tools/{name}"))
        .header(HOST, host)
        .header(AUTHORIZATION, authorization)
        .header(CONTENT_TYPE, "application/json")
        .body(Full::new(Bytes::from(body.to_vec())))
        .ok()
}

async fn exchange(stream: TcpStream, request: Request<Full<Bytes>>) -> HttpOutcome {
    let io = TokioIo::new(stream);
    let (mut sender, connection) = match hyper::client::conn::http1::handshake(io).await {
        Ok(pair) => pair,
        Err(_) => return HttpOutcome::NotConnected,
    };
    let call = async move {
        let response = match sender.send_request(request).await {
            Ok(response) => response,
            Err(_) => return HttpOutcome::Lost,
        };
        read_answer(response.status(), response.into_body()).await
    };
    let connection = async move {
        let _ = connection.await;
    };
    tokio::pin!(call);
    tokio::pin!(connection);
    let finished = tokio::select! {
        biased;
        outcome = call.as_mut() => Some(outcome),
        _ = connection.as_mut() => None,
    };
    match finished {
        Some(outcome) => outcome,
        None => call.as_mut().await,
    }
}

async fn read_answer(status: StatusCode, mut body: Incoming) -> HttpOutcome {
    let code = status.as_u16();
    let mut bytes = Vec::new();
    loop {
        match body.frame().await {
            Some(Ok(frame)) => {
                if let Ok(data) = frame.into_data() {
                    if bytes.len().saturating_add(data.len()) > MAX_ANSWER_BYTES {
                        return HttpOutcome::TooLarge;
                    }
                    bytes.extend_from_slice(&data);
                }
            }
            Some(Err(_)) => return HttpOutcome::Lost,
            None => break,
        }
    }
    HttpOutcome::Response {
        status: code,
        body: bytes,
    }
}
