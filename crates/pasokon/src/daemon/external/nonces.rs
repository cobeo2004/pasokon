//! Short-lived, single-use links that open an external viewer page.

use std::collections::VecDeque;

use pasokon_core::SpaceId;

use crate::daemon::auth::Token;

/// How long a one-time viewer link stays good.
pub(crate) const NONCE_TTL_MS: u64 = 60_000;

/// One unused viewer link: its token, Space, lease epoch and expiry.
pub(crate) struct Nonce {
    pub(crate) token: Token,
    pub(crate) space: SpaceId,
    pub(crate) epoch: u64,
    pub(crate) expires_at: u64,
}

/// At most 32 unused links in the daemon, oldest first.
pub(crate) struct Nonces {
    entries: VecDeque<Nonce>,
}

impl Nonces {
    pub(crate) fn new() -> Self {
        Self {
            entries: VecDeque::new(),
        }
    }

    /// Adds one link, dropping the oldest when 32 are already waiting.
    pub(crate) fn push(&mut self, nonce: Nonce) {
        while self.entries.len() >= 32 {
            self.entries.pop_front();
        }
        self.entries.push_back(nonce);
    }

    /// Takes out the matching link, if any; a link works only once.
    pub(crate) fn take(&mut self, candidate: &str) -> Option<Nonce> {
        let index = self
            .entries
            .iter()
            .position(|entry| entry.token.matches(candidate.as_bytes()))?;
        self.entries.remove(index)
    }

    /// Drops every unused link for one Space.
    pub(crate) fn take_space(&mut self, space: SpaceId) {
        self.entries.retain(|entry| entry.space != space);
    }
}
