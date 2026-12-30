//! Random operator and agent bearer tokens.

use pasokon_core::{CoreError, ErrorCode};
use subtle::ConstantTimeEq;

const TOKEN_BYTES: usize = 32;
const HEX: &[u8; 16] = b"0123456789abcdef";

/// A 32-byte random token encoded as 64 lowercase hex characters.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Token(String);

impl Token {
    /// Makes a new random token.
    pub(crate) fn generate() -> Result<Self, CoreError> {
        let mut bytes = [0u8; TOKEN_BYTES];
        getrandom::fill(&mut bytes).map_err(|_| token_error())?;
        let mut text = String::with_capacity(TOKEN_BYTES * 2);
        for byte in bytes {
            text.push(HEX[usize::from(byte >> 4)] as char);
            text.push(HEX[usize::from(byte & 0x0f)] as char);
        }
        Ok(Self(text))
    }

    /// Returns the hex text of the token.
    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }

    /// Compares the token with a candidate in constant time.
    pub(crate) fn matches(&self, candidate: &[u8]) -> bool {
        self.0.as_bytes().ct_eq(candidate).into()
    }
}

/// The two tokens a running daemon hands out.
pub(crate) struct Tokens {
    pub(crate) operator: Token,
    pub(crate) agent: Token,
}

impl Tokens {
    /// Makes one operator token and one agent token.
    pub(crate) fn generate() -> Result<Self, CoreError> {
        Ok(Self {
            operator: Token::generate()?,
            agent: Token::generate()?,
        })
    }
}

fn token_error() -> CoreError {
    CoreError::new(
        ErrorCode::BackendFailed,
        "The service could not create its tokens.",
    )
}
