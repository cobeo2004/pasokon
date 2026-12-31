//! The three viewer profiles and the frame codecs a viewer may offer.

use std::time::Duration;

use serde::Deserialize;
use tokio::time::Instant;

use super::record::EndWhy;
use super::run::Runner;

/// One viewer profile from the plugin protocol.
#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Profile {
    Panel,
    Tab,
    Idle,
}

/// One frame codec from the plugin protocol.
#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Codec {
    H264,
    Jpeg,
}

impl Profile {
    pub(crate) fn max_dimension(self) -> u32 {
        match self {
            Self::Panel => 960,
            Self::Tab => 1600,
            Self::Idle => 960,
        }
    }

    pub(crate) fn max_fps(self) -> u32 {
        match self {
            Self::Panel => 12,
            Self::Tab => 15,
            Self::Idle => 0,
        }
    }

    pub(crate) fn bitrate_kbps(self) -> u32 {
        match self {
            Self::Panel => 2000,
            Self::Tab => 4000,
            Self::Idle => 0,
        }
    }

    pub(crate) fn still_interval(self) -> Duration {
        match self {
            Self::Panel => Duration::from_nanos(1_000_000_000 / 12),
            Self::Tab => Duration::from_nanos(1_000_000_000 / 15),
            Self::Idle => Duration::from_secs(2),
        }
    }

    pub(crate) fn uses_video(self, codecs: &[Codec]) -> bool {
        self != Self::Idle && codecs.contains(&Codec::H264)
    }
}

impl Runner {
    pub(super) fn next_deadline(&self) -> Option<Instant> {
        [self.retry_at, self.key_wait, self.next_still]
            .into_iter()
            .flatten()
            .min()
    }

    pub(super) fn uses_video(&self) -> bool {
        self.profile.uses_video(&self.codecs)
    }

    pub(super) async fn change_profile(&mut self, profile: Profile) -> Option<EndWhy> {
        self.profile = profile;
        self.gate.set_profile(profile);
        self.active = None;
        self.key_wait = None;
        self.retry_at = None;
        self.next_still = None;
        self.pending_still = None;
        self.last_still = None;
        self.last_still_size = None;
        self.reopen().await
    }
}
