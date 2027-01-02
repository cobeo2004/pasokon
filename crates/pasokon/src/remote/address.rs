//! Parsing and normalizing remote computer addresses.

use cua_spacesd_client::{Endpoint, EndpointKind};
use pasokon_core::{CoreError, ErrorCode};

const MAX_LENGTH: usize = 2048;
const SCHEME: &str = "Enter an address that starts with https://.";
const INVALID: &str = "The address is not valid.";
const HTTPS_ONLY: &str = "Use an https address. Plain http only works for this Mac.";
const RELAY: &str = "Cua relay addresses do not work here.";

/// Parses a remote address, keeping only direct https or loopback http URLs.
pub fn parse(input: &str) -> Result<Endpoint, CoreError> {
    let trimmed = input.trim();
    let length = trimmed.chars().count();
    if length == 0 || length > MAX_LENGTH {
        return Err(invalid(SCHEME));
    }
    let lower = trimmed.to_ascii_lowercase();
    if !lower.starts_with("https://") && !lower.starts_with("http://") {
        return Err(invalid(SCHEME));
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(invalid(INVALID));
    }
    if trimmed.contains('?') || trimmed.contains('#') {
        return Err(invalid(INVALID));
    }
    let endpoint = Endpoint::parse(trimmed).map_err(|_| invalid(INVALID))?;
    let url = endpoint.base_url();
    // The saved text is percent-encoded and is parsed again after a restart.
    if url.as_str().len() > MAX_LENGTH {
        return Err(invalid(INVALID));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(invalid(INVALID));
    }
    if url.scheme() == "http" {
        let host = endpoint.host();
        if host != "127.0.0.1" && host != "[::1]" && host != "localhost" {
            return Err(invalid(HTTPS_ONLY));
        }
    }
    if matches!(endpoint.kind(), EndpointKind::Relay { .. }) {
        return Err(invalid(RELAY));
    }
    Ok(endpoint)
}

/// Returns the normalized base URL text saved in the state file.
pub fn saved(endpoint: &Endpoint) -> String {
    endpoint.base_url().as_str().to_string()
}

fn invalid(message: &'static str) -> CoreError {
    CoreError::new(ErrorCode::InvalidInput, message)
}
