//! Fixed security headers, error pages and header filtering for `/x`.

use axum::body::Body;
use axum::http::header::{
    CONNECTION, CONTENT_TYPE, REFERRER_POLICY, UPGRADE, X_CONTENT_TYPE_OPTIONS,
};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::response::Response;

use crate::daemon::log;

const CSP_CALL: &str = "default-src 'none'; sandbox";
const CSP_CLOSED: &str = "default-src 'none'; style-src 'unsafe-inline'";
const PERMISSIONS_POLICY: &str = "microphone=(), camera=(), clipboard-read=(), clipboard-write=(), fullscreen=(self), keyboard-map=(self)";
const CLOSED_HTML: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Viewer closed</title></head><body style=\"margin:2rem;font-family:system-ui,sans-serif;color:#222;background:#fff\"><p>This viewer is closed. Open it again from Orca.</p></body></html>";
const WRONG_HTML: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Viewer unavailable</title></head><body style=\"margin:2rem;font-family:system-ui,sans-serif;color:#222;background:#fff\"><p>This computer's viewer page is not the one pasokon knows.</p></body></html>";

pub(crate) fn refused(status: StatusCode) -> Response {
    log::refused(status.as_u16());
    let mut response = Response::new(Body::empty());
    *response.status_mut() = status;
    response
}

pub(crate) async fn not_found() -> Response {
    refused(StatusCode::NOT_FOUND)
}

pub(crate) fn closed_page() -> Response {
    fixed_page(StatusCode::UNAUTHORIZED, CLOSED_HTML)
}

pub(crate) fn closed_error() -> Response {
    fixed_page(StatusCode::BAD_GATEWAY, CLOSED_HTML)
}

pub(crate) fn wrong_page() -> Response {
    fixed_page(StatusCode::BAD_GATEWAY, WRONG_HTML)
}

fn fixed_page(status: StatusCode, html: &'static str) -> Response {
    log::refused(status.as_u16());
    let mut response = Response::new(Body::from(html));
    *response.status_mut() = status;
    let headers = response.headers_mut();
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    headers.insert(
        "content-security-policy",
        HeaderValue::from_static(CSP_CLOSED),
    );
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    response
}

pub(crate) fn page_response(content_type: &'static str, bytes: &[u8], port: u16) -> Response {
    let mut response = Response::new(Body::from(bytes.to_vec()));
    let headers = response.headers_mut();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static(content_type));
    headers.insert(REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(
        "cross-origin-opener-policy",
        HeaderValue::from_static("same-origin"),
    );
    headers.insert(
        "permissions-policy",
        HeaderValue::from_static(PERMISSIONS_POLICY),
    );
    let csp = format!(
        "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' blob: data:; media-src 'self' blob:; worker-src 'self' blob:; connect-src 'self' ws://127.0.0.1:{port}; frame-ancestors 'none'; base-uri 'none'; form-action 'none'"
    );
    if let Ok(value) = HeaderValue::from_str(&csp) {
        headers.insert("content-security-policy", value);
    }
    response
}

pub(crate) fn call_answer(status: StatusCode, source: &HeaderMap, body: Vec<u8>) -> Response {
    let mut response = Response::new(Body::from(body));
    *response.status_mut() = status;
    let headers = response.headers_mut();
    for name in ["content-type", "grpc-status", "grpc-message"] {
        for value in source.get_all(name) {
            headers.append(name, value.clone());
        }
    }
    call_security_headers(headers);
    response
}

pub(crate) fn empty_answer(status: StatusCode) -> Response {
    let mut response = Response::new(Body::empty());
    *response.status_mut() = status;
    call_security_headers(response.headers_mut());
    response
}

fn call_security_headers(headers: &mut HeaderMap) {
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    headers.insert(
        "content-security-policy",
        HeaderValue::from_static(CSP_CALL),
    );
}

pub(crate) fn upgrade_response(status: StatusCode, source: &HeaderMap) -> Response {
    let mut response = Response::new(Body::empty());
    *response.status_mut() = status;
    let headers = response.headers_mut();
    for (name, value) in source.iter() {
        if is_ws_header(name) {
            headers.append(name.clone(), value.clone());
        }
    }
    response
}

pub(crate) fn ws_request_headers(source: &HeaderMap) -> Vec<(HeaderName, HeaderValue)> {
    let mut headers = Vec::new();
    for (name, value) in source.iter() {
        if is_ws_header(name) {
            headers.push((name.clone(), value.clone()));
        }
    }
    headers
}

pub(crate) fn is_websocket(headers: &HeaderMap) -> bool {
    headers
        .get(UPGRADE)
        .is_some_and(|value| value.as_bytes().eq_ignore_ascii_case(b"websocket"))
}

fn is_ws_header(name: &HeaderName) -> bool {
    name == UPGRADE || name == CONNECTION || name.as_str().starts_with("sec-websocket-")
}
