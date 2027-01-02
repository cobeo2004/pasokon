//! The ready address of a project's server.

use std::fmt;

pub(crate) const MAX_READY_URL_CHARS: usize = 2_048;
pub(crate) const READY_URL_ERROR: &str =
    "readyUrl must be an http or https address on localhost or 127.0.0.1.";

/// A loopback address the project's server answers on.
#[derive(Clone, PartialEq, Eq)]
pub struct ReadyUrl {
    /// Whether the address uses https.
    pub https: bool,
    /// `localhost` or `127.0.0.1`.
    pub host: String,
    /// The port, with the scheme's default filled in.
    pub port: u16,
    /// The path and query, at least `/`.
    pub path: String,
}

impl ReadyUrl {
    /// The address written back, with the default port left out.
    pub fn text(&self) -> String {
        let scheme = if self.https { "https" } else { "http" };
        let default_port = if self.https { 443 } else { 80 };
        let port = if self.port == default_port {
            String::new()
        } else {
            format!(":{}", self.port)
        };
        let path = if self.path.is_empty() {
            "/".to_string()
        } else if self.path.starts_with('/') {
            self.path.clone()
        } else {
            format!("/{}", self.path)
        };
        format!("{scheme}://{}{port}{path}", self.host)
    }
}

impl fmt::Debug for ReadyUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ReadyUrl([private])")
    }
}

pub(crate) fn parse_ready_url(text: &str) -> Option<ReadyUrl> {
    if text.chars().count() > MAX_READY_URL_CHARS {
        return None;
    }
    if !text.bytes().all(|b| (0x21..=0x7e).contains(&b)) {
        return None;
    }
    if text.contains('#') || text.contains('@') || text.contains('\\') {
        return None;
    }
    let (scheme, rest) = text.split_once("://")?;
    let https = if scheme.eq_ignore_ascii_case("http") {
        false
    } else if scheme.eq_ignore_ascii_case("https") {
        true
    } else {
        return None;
    };
    let (host, after) = if rest.len() >= 9 && rest[..9].eq_ignore_ascii_case("localhost") {
        ("localhost", &rest[9..])
    } else if let Some(after) = rest.strip_prefix("127.0.0.1") {
        ("127.0.0.1", after)
    } else {
        return None;
    };
    let default_port = if https { 443 } else { 80 };
    let (port, tail) = if after.is_empty() {
        (default_port, "")
    } else if let Some(port_rest) = after.strip_prefix(':') {
        let end = port_rest
            .find(|c| c == '/' || c == '?')
            .unwrap_or(port_rest.len());
        let digits = &port_rest[..end];
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let port: u32 = digits.parse().ok()?;
        if !(1..=65_535).contains(&port) {
            return None;
        }
        (port as u16, &port_rest[end..])
    } else if after.starts_with('/') || after.starts_with('?') {
        (default_port, after)
    } else {
        return None;
    };
    let path = if tail.is_empty() {
        "/".to_string()
    } else if tail.starts_with('/') {
        tail.to_string()
    } else if tail.starts_with('?') {
        format!("/{tail}")
    } else {
        return None;
    };
    Some(ReadyUrl {
        https,
        host: host.to_string(),
        port,
        path,
    })
}
