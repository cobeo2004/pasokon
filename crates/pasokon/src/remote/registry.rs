//! The in-memory table of remote computers and their checks.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};

use cua_spacesd_client::{Endpoint, SpacesdClient};
use pasokon_core::{Backend, SpaceId, State};

use super::address;
use super::token::RemoteToken;
use super::trouble::Trouble;

/// One remote computer's endpoint, token, last trouble and kept probe client.
pub struct Entry {
    /// The normalized endpoint.
    pub endpoint: Endpoint,
    /// The current token, if one was given.
    pub token: Option<RemoteToken>,
    /// The last trouble, if any.
    pub trouble: Option<Trouble>,
    /// Consecutive unanswered checks.
    pub misses: u8,
    /// The client kept for capability checks.
    pub probe: Option<SpacesdClient>,
}

/// A snapshot of the pieces one check needs.
pub(crate) struct CheckInput {
    pub(crate) endpoint: Endpoint,
    pub(crate) token: RemoteToken,
    pub(crate) misses: u8,
    pub(crate) probe: Option<SpacesdClient>,
}

/// Remote entries guarded by one standard-library mutex.
pub struct Remotes {
    entries: Mutex<BTreeMap<SpaceId, Entry>>,
}

impl Remotes {
    /// Builds the table from loaded records; every entry waits for its token.
    pub(crate) fn from_state(state: &State) -> Self {
        let mut entries = BTreeMap::new();
        for (id, record) in &state.spaces {
            if record.backend != Backend::Remote {
                continue;
            }
            let Some(saved) = &record.remote_address else {
                continue;
            };
            let Ok(endpoint) = address::parse(saved.expose()) else {
                continue;
            };
            entries.insert(
                *id,
                Entry {
                    endpoint,
                    token: None,
                    trouble: Some(Trouble::WaitingForToken),
                    misses: 0,
                    probe: None,
                },
            );
        }
        Self {
            entries: Mutex::new(entries),
        }
    }

    fn lock(&self) -> MutexGuard<'_, BTreeMap<SpaceId, Entry>> {
        match self.entries.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    pub(crate) fn insert(&self, id: SpaceId, entry: Entry) {
        self.lock().insert(id, entry);
    }

    pub(crate) fn remove(&self, id: SpaceId) {
        self.lock().remove(&id);
    }

    pub(crate) fn has_token(&self, id: SpaceId) -> bool {
        self.lock()
            .get(&id)
            .is_some_and(|entry| entry.token.is_some())
    }

    pub(crate) fn connection(&self, id: SpaceId) -> Option<(Endpoint, Option<RemoteToken>)> {
        self.lock()
            .get(&id)
            .map(|entry| (entry.endpoint.clone(), entry.token.clone()))
    }

    pub(crate) fn check_input(&self, id: SpaceId) -> Option<CheckInput> {
        let entries = self.lock();
        let entry = entries.get(&id)?;
        Some(CheckInput {
            endpoint: entry.endpoint.clone(),
            token: entry.token.clone()?,
            misses: entry.misses,
            probe: entry.probe.clone(),
        })
    }

    pub(crate) fn set_token(&self, id: SpaceId, token: Option<RemoteToken>) {
        let mut entries = self.lock();
        let Some(entry) = entries.get_mut(&id) else {
            return;
        };
        entry.probe = None;
        entry.misses = 0;
        entry.trouble = match &token {
            Some(_) => None,
            None => Some(Trouble::TokenMissing),
        };
        entry.token = token;
    }

    pub(crate) fn token_matches(&self, id: SpaceId, token: &RemoteToken) -> bool {
        self.lock()
            .get(&id)
            .is_some_and(|entry| entry.token.as_ref() == Some(token))
    }

    pub(crate) fn set_probe(&self, id: SpaceId, token: &RemoteToken, client: SpacesdClient) {
        let mut entries = self.lock();
        if let Some(entry) = entries.get_mut(&id)
            && entry.token.as_ref() == Some(token)
        {
            entry.probe = Some(client);
        }
    }

    /// Resets misses on success; false when the token changed meanwhile.
    pub(crate) fn mark_success(&self, id: SpaceId, token: &RemoteToken, misses: u8) -> bool {
        let mut entries = self.lock();
        let Some(entry) = entries.get_mut(&id) else {
            return false;
        };
        if entry.token.as_ref() != Some(token) || entry.misses != misses {
            return false;
        }
        entry.misses = 0;
        entry.trouble = None;
        true
    }

    /// Applies a failure; returns None when stale, else (acts, changed).
    pub(crate) fn mark_failure(
        &self,
        id: SpaceId,
        token: &RemoteToken,
        trouble: Trouble,
        misses: u8,
    ) -> Option<(bool, bool)> {
        let mut entries = self.lock();
        let entry = entries.get_mut(&id)?;
        if entry.token.as_ref() != Some(token) || entry.misses != misses {
            return None;
        }
        if trouble == Trouble::NotAnswering {
            entry.misses = entry.misses.saturating_add(1);
            if entry.misses < 2 {
                return Some((false, false));
            }
        } else {
            entry.misses = 0;
        }
        let changed = entry.trouble != Some(trouble);
        entry.trouble = Some(trouble);
        Some((true, changed))
    }

    pub(crate) fn mark_ok(&self, id: SpaceId, token: &RemoteToken) {
        if let Some(entry) = self.lock().get_mut(&id)
            && entry.token.as_ref() == Some(token)
        {
            entry.misses = 0;
            entry.trouble = None;
        }
    }

    pub(crate) fn set_trouble(&self, id: SpaceId, trouble: Trouble) {
        if let Some(entry) = self.lock().get_mut(&id) {
            entry.trouble = Some(trouble);
            entry.misses = 0;
        }
    }

    /// Why a computer without a token cannot start.
    pub(crate) fn without_token(&self, id: SpaceId) -> Trouble {
        match self.lock().get(&id).and_then(|entry| entry.trouble) {
            Some(Trouble::WaitingForToken) => Trouble::WaitingForToken,
            _ => Trouble::TokenMissing,
        }
    }

    pub(crate) fn trouble_text(&self, id: SpaceId) -> &'static str {
        self.lock()
            .get(&id)
            .and_then(|entry| entry.trouble)
            .unwrap_or(Trouble::NotAnswering)
            .text()
    }
}
