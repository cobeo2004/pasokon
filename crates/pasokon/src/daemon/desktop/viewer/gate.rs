//! The H.264 size gate, key-frame wait and step-down decision.

use super::profile::Profile;

/// Orca's largest single frame payload.
pub(crate) const MAX_FRAME_BYTES: usize = 184_320;
/// The sizes a stream steps down through, largest first.
pub(crate) const DIMENSIONS: [u32; 5] = [1600, 1280, 960, 720, 540];

/// What a packet looks like without its bytes.
pub(crate) struct PacketInfo {
    pub(crate) codec_epoch: u64,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) key: bool,
    pub(crate) size: usize,
}

/// What the gate decided about one packet.
pub(crate) struct Outcome {
    pub(crate) epoch: u64,
    pub(crate) send: bool,
    pub(crate) request_key: bool,
    pub(crate) step_down: bool,
}

/// The size limit, key-frame wait and step-down state for one viewer.
pub(crate) struct Gate {
    epoch: u64,
    max_dimension: u32,
    bitrate_kbps: u32,
    waiting_key: bool,
    size_drops: u32,
    last_codec_epoch: Option<u64>,
    last_size: Option<(u32, u32)>,
}

impl Gate {
    pub(crate) fn new(profile: Profile) -> Self {
        Self {
            epoch: 0,
            max_dimension: profile.max_dimension(),
            bitrate_kbps: profile.bitrate_kbps(),
            waiting_key: true,
            size_drops: 0,
            last_codec_epoch: None,
            last_size: None,
        }
    }

    pub(crate) fn epoch(&self) -> u64 {
        self.epoch
    }

    pub(crate) fn max_dimension(&self) -> u32 {
        self.max_dimension
    }

    pub(crate) fn set_max_dimension(&mut self, max_dimension: u32) {
        self.max_dimension = max_dimension;
    }

    pub(crate) fn bitrate_kbps(&self) -> u32 {
        self.bitrate_kbps
    }

    pub(crate) fn set_profile(&mut self, profile: Profile) {
        self.max_dimension = profile.max_dimension();
        self.bitrate_kbps = profile.bitrate_kbps();
        self.waiting_key = true;
        self.size_drops = 0;
        self.last_codec_epoch = None;
        self.last_size = None;
    }

    /// Starts a new media session (or stills session), raising our epoch.
    pub(crate) fn new_session(&mut self) {
        self.epoch = self.epoch.saturating_add(1);
        self.waiting_key = true;
        self.size_drops = 0;
        self.last_codec_epoch = None;
        self.last_size = None;
    }

    /// Raises the epoch for a stills size change in the same session.
    pub(crate) fn bump_epoch(&mut self) {
        self.epoch = self.epoch.saturating_add(1);
    }

    /// Decides what to do with one H.264 packet.
    pub(crate) fn on_packet(&mut self, info: &PacketInfo) -> Outcome {
        let new_codec_epoch = self
            .last_codec_epoch
            .is_some_and(|value| value != info.codec_epoch);
        let new_size = self
            .last_size
            .is_some_and(|value| value != (info.width, info.height));
        if new_codec_epoch || new_size {
            self.epoch = self.epoch.saturating_add(1);
            self.waiting_key = true;
            self.size_drops = 0;
        }
        self.last_codec_epoch = Some(info.codec_epoch);
        self.last_size = Some((info.width, info.height));
        if info.size > MAX_FRAME_BYTES {
            self.size_drops = self.size_drops.saturating_add(1);
            self.waiting_key = true;
            let stepped = self.size_drops >= 2 && self.step_down();
            return Outcome {
                epoch: self.epoch,
                send: false,
                request_key: !stepped,
                step_down: stepped,
            };
        }
        if self.waiting_key {
            if info.key {
                self.waiting_key = false;
                self.size_drops = 0;
                return Outcome {
                    epoch: self.epoch,
                    send: true,
                    request_key: false,
                    step_down: false,
                };
            }
            return Outcome {
                epoch: self.epoch,
                send: false,
                request_key: false,
                step_down: false,
            };
        }
        self.size_drops = 0;
        Outcome {
            epoch: self.epoch,
            send: true,
            request_key: false,
            step_down: false,
        }
    }

    /// Handles a frame that could not go into the output channel.
    pub(crate) fn on_channel_full(&mut self) {
        self.waiting_key = true;
    }

    /// Returns the next smaller dimension, or `None` at the floor.
    pub(crate) fn next_dimension(&self) -> Option<u32> {
        dimension_below(self.max_dimension)
    }

    fn step_down(&mut self) -> bool {
        let Some(next) = self.next_dimension() else {
            return false;
        };
        self.max_dimension = next;
        self.bitrate_kbps = (self.bitrate_kbps / 2).max(500);
        true
    }
}

/// The next smaller size in the step-down list, if any.
pub(crate) fn dimension_below(current: u32) -> Option<u32> {
    DIMENSIONS
        .iter()
        .copied()
        .find(|dimension| *dimension < current)
}
