//! One TCP connection and hyper HTTP/1 client to a Space's own port.

use std::time::Duration;

use axum::http::header::{CONTENT_LENGTH, HOST};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, Request, StatusCode};
use cua_spacesd_client::Endpoint;
use http_body_util::{BodyExt, Full};
use hyper::body::{Bytes, Incoming};
use hyper_util::rt::TokioIo;
use tokio::net::TcpStream;

/// One whole HTTP answer from a Space.
pub(crate) struct Answer {
    pub(crate) status: StatusCode,
    pub(crate) headers: HeaderMap,
    pub(crate) body: Vec<u8>,
}

/// The result of one upstream WebSocket handshake.
pub(crate) struct UpgradeAnswer {
    pub(crate) status: StatusCode,
    pub(crate) headers: HeaderMap,
    pub(crate) io: Option<TokioIo<hyper::upgrade::Upgraded>>,
}

/// Sends one request to the Space and reads its whole answer.
pub(crate) async fn http(
    endpoint: &Endpoint,
    method: Method,
    path_and_query: &str,
    headers: Vec<(HeaderName, HeaderValue)>,
    body: Vec<u8>,
    limit: Duration,
    max_answer: usize,
) -> Result<Answer, ()> {
    let Some((target, host)) = target(endpoint, path_and_query) else {
        return Err(());
    };
    let work = async move {
        let stream = TcpStream::connect((endpoint.host(), endpoint.port()))
            .await
            .map_err(|_| ())?;
        let (mut sender, conn) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
            .await
            .map_err(|_| ())?;
        tokio::spawn(async move {
            let _ = conn.await;
        });
        let request = build_request(method, &target, &host, &headers, body)?;
        let response = sender.send_request(request).await.map_err(|_| ())?;
        let (parts, incoming) = response.into_parts();
        let body = read_body(incoming, max_answer).await?;
        Ok(Answer {
            status: parts.status,
            headers: parts.headers,
            body,
        })
    };
    match tokio::time::timeout(limit, work).await {
        Ok(result) => result,
        Err(_) => Err(()),
    }
}

/// Makes one WebSocket handshake to the Space and keeps its raw byte stream.
pub(crate) async fn websocket(
    endpoint: &Endpoint,
    path_and_query: &str,
    headers: Vec<(HeaderName, HeaderValue)>,
    limit: Duration,
) -> Result<UpgradeAnswer, ()> {
    let Some((target, host)) = target(endpoint, path_and_query) else {
        return Err(());
    };
    let work = async move {
        let stream = TcpStream::connect((endpoint.host(), endpoint.port()))
            .await
            .map_err(|_| ())?;
        let (mut sender, conn) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
            .await
            .map_err(|_| ())?;
        tokio::spawn(async move {
            let _ = conn.with_upgrades().await;
        });
        let request = build_request(Method::GET, &target, &host, &headers, Vec::new())?;
        let mut response = sender.send_request(request).await.map_err(|_| ())?;
        let status = response.status();
        let headers = response.headers().clone();
        if status == StatusCode::SWITCHING_PROTOCOLS {
            let upgrade = hyper::upgrade::on(&mut response);
            let upgraded = upgrade.await.map_err(|_| ())?;
            drop(sender);
            return Ok(UpgradeAnswer {
                status,
                headers,
                io: Some(TokioIo::new(upgraded)),
            });
        }
        Ok(UpgradeAnswer {
            status,
            headers,
            io: None,
        })
    };
    match tokio::time::timeout(limit, work).await {
        Ok(result) => result,
        Err(_) => Err(()),
    }
}

fn target(endpoint: &Endpoint, path_and_query: &str) -> Option<(String, HeaderValue)> {
    if endpoint.is_tls() || !path_and_query.starts_with('/') {
        return None;
    }
    let target = format!("{}{}", endpoint.path_prefix(), path_and_query);
    let origin = endpoint.origin();
    let authority = origin.strip_prefix("http://")?;
    let host = HeaderValue::from_str(authority).ok()?;
    Some((target, host))
}

fn build_request(
    method: Method,
    target: &str,
    host: &HeaderValue,
    headers: &[(HeaderName, HeaderValue)],
    body: Vec<u8>,
) -> Result<Request<Full<Bytes>>, ()> {
    let mut request = Request::builder()
        .method(method)
        .uri(target)
        .body(Full::new(Bytes::from(body)))
        .map_err(|_| ())?;
    request.headers_mut().insert(HOST, host.clone());
    for (name, value) in headers {
        if *name == HOST || *name == CONTENT_LENGTH {
            continue;
        }
        request.headers_mut().append(name.clone(), value.clone());
    }
    Ok(request)
}

async fn read_body(mut incoming: Incoming, max_answer: usize) -> Result<Vec<u8>, ()> {
    let mut body = Vec::new();
    while let Some(frame) = incoming.frame().await {
        let frame = frame.map_err(|_| ())?;
        if let Ok(data) = frame.into_data() {
            if body.len().saturating_add(data.len()) > max_answer {
                return Err(());
            }
            body.extend_from_slice(&data);
        }
    }
    Ok(body)
}
