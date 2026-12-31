//! The shape of an agent action and its wire form.

use std::time::{SystemTime, UNIX_EPOCH};

use cua_spacesd_client::pb::MouseButton;
use serde::Serialize;

/// What the agent did with the mouse or keyboard.
#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Kind {
    Move,
    Click,
    DoubleClick,
    RightClick,
    Drag,
    Scroll,
    Type,
    Key,
}

impl Kind {
    /// The click kind for a button code and count.
    pub(crate) fn click(button: i32, count: u32) -> Self {
        if button == MouseButton::Right as i32 {
            Self::RightClick
        } else if matches!(count, 2 | 3) {
            Self::DoubleClick
        } else {
            Self::Click
        }
    }
}

/// One action to show, in desktop pixels.
#[derive(Clone, Copy)]
pub(crate) struct Shown {
    pub(crate) kind: Kind,
    pub(crate) at: Option<(f64, f64)>,
    pub(crate) to: Option<(f64, f64)>,
    pub(crate) sent_at: u64,
}

impl Shown {
    pub(crate) const fn point(kind: Kind, x: f64, y: f64) -> Self {
        Self {
            kind,
            at: Some((x, y)),
            to: None,
            sent_at: 0,
        }
    }

    pub(crate) const fn drag(from: (f64, f64), to: (f64, f64)) -> Self {
        Self {
            kind: Kind::Drag,
            at: Some(from),
            to: Some(to),
            sent_at: 0,
        }
    }

    pub(crate) const fn only(kind: Kind) -> Self {
        Self {
            kind,
            at: None,
            to: None,
            sent_at: 0,
        }
    }
}

/// One action as it leaves the daemon.
#[derive(Serialize)]
pub(crate) struct ActionOut {
    pub(crate) seq: u64,
    pub(crate) at: u64,
    pub(crate) kind: Kind,
    pub(crate) x: Option<f64>,
    pub(crate) y: Option<f64>,
    #[serde(rename = "toX", skip_serializing_if = "Option::is_none")]
    pub(crate) to_x: Option<f64>,
    #[serde(rename = "toY", skip_serializing_if = "Option::is_none")]
    pub(crate) to_y: Option<f64>,
}

impl ActionOut {
    pub(crate) fn new(
        seq: u64,
        at: u64,
        kind: Kind,
        place: Option<(f64, f64)>,
        to: Option<(f64, f64)>,
    ) -> Self {
        let (x, y) = match place {
            Some((x, y)) => (Some(x), Some(y)),
            None => (None, None),
        };
        let (to_x, to_y) = match to {
            Some((x, y)) => (Some(x), Some(y)),
            None => (None, None),
        };
        Self {
            seq,
            at,
            kind,
            x,
            y,
            to_x,
            to_y,
        }
    }
}

/// Current wall-clock time in milliseconds since 1970.
pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}
