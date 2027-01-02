//! One-time codes from authenticator secrets (RFC 6238).

use data_encoding::BASE32_NOPAD;
use hmac::{Hmac, Mac};
use sha1::Sha1;

use crate::shared::{CoreError, ErrorCode, Private};

const PERIOD: u64 = 30;
const DIGITS: u32 = 1_000_000;
const MIN_CHARS: usize = 16;
const MAX_CHARS: usize = 128;
const INVALID: &str = "That is not a valid authenticator secret.";

type HmacSha1 = Hmac<Sha1>;

/// Returns the six-digit code for a base32 secret at a Unix time.
pub fn code(secret: &str, unix_seconds: u64) -> Result<Private, CoreError> {
    let key = decode_secret(secret)?;
    let mut mac = HmacSha1::new_from_slice(&key).map_err(|_| invalid())?;
    let counter = unix_seconds / PERIOD;
    mac.update(&counter.to_be_bytes());
    let digest = mac.finalize().into_bytes();
    let offset = usize::from(digest[19] & 0x0f);
    let binary = ((u32::from(digest[offset]) & 0x7f) << 24)
        | (u32::from(digest[offset + 1]) << 16)
        | (u32::from(digest[offset + 2]) << 8)
        | u32::from(digest[offset + 3]);
    let value = binary % DIGITS;
    Ok(Private::new(format!("{value:06}")))
}

/// Returns the seconds left in the current 30-second window.
pub fn seconds_left(unix_seconds: u64) -> u64 {
    PERIOD - unix_seconds % PERIOD
}

fn decode_secret(secret: &str) -> Result<Vec<u8>, CoreError> {
    let chars = secret.chars().count();
    if !(MIN_CHARS..=MAX_CHARS).contains(&chars) {
        return Err(invalid());
    }
    let key = BASE32_NOPAD
        .decode(secret.as_bytes())
        .map_err(|_| invalid())?;
    if BASE32_NOPAD.encode(&key) != secret {
        return Err(invalid());
    }
    Ok(key)
}

fn invalid() -> CoreError {
    CoreError::new(ErrorCode::InvalidInput, INVALID)
}
