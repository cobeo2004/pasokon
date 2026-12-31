//! The InputEvent body, its checks and joining neighbouring moves.

use std::collections::BTreeSet;

use cua_spacesd_client::pb;
use serde::Deserialize;

pub(crate) const MAX_EVENTS: usize = 64;
pub(crate) const MAX_TEXT_CHARS: usize = 64;
pub(crate) const MAX_SCROLL_PIXELS: f64 = 100_000.0;

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Modifier {
    Shift,
    Control,
    Alt,
    Meta,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Button {
    Left,
    Middle,
    Right,
}

impl Button {
    pub(crate) fn mouse_code(self) -> i32 {
        let button = match self {
            Self::Left => pb::MouseButton::Left,
            Self::Middle => pb::MouseButton::Middle,
            Self::Right => pb::MouseButton::Right,
        };
        button as i32
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum InputEvent {
    Move {
        x: f64,
        y: f64,
        #[serde(rename = "mods")]
        _mods: Vec<Modifier>,
    },
    Button {
        button: Button,
        down: bool,
        x: f64,
        y: f64,
        #[serde(rename = "mods")]
        _mods: Vec<Modifier>,
    },
    Scroll {
        x: f64,
        y: f64,
        dx: f64,
        dy: f64,
        #[serde(rename = "mods")]
        _mods: Vec<Modifier>,
    },
    Key {
        key: String,
        code: String,
        down: bool,
        repeat: bool,
        #[serde(rename = "mods")]
        _mods: Vec<Modifier>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct InputBody {
    pub(crate) epoch: u64,
    pub(crate) events: Vec<InputEvent>,
}

impl InputBody {
    /// Checks the whole batch before anything is sent.
    pub(crate) fn valid(&self) -> bool {
        if self.events.len() > MAX_EVENTS {
            return false;
        }
        self.events.iter().all(event_valid)
    }
}

fn event_valid(event: &InputEvent) -> bool {
    match event {
        InputEvent::Move { x, y, .. } => unit(*x) && unit(*y),
        InputEvent::Button { x, y, .. } => unit(*x) && unit(*y),
        InputEvent::Scroll { x, y, dx, dy, .. } => {
            unit(*x)
                && unit(*y)
                && dx.is_finite()
                && dy.is_finite()
                && dx.abs() <= MAX_SCROLL_PIXELS
                && dy.abs() <= MAX_SCROLL_PIXELS
        }
        InputEvent::Key { key, code, .. } => {
            key.chars().count() <= MAX_TEXT_CHARS && code.chars().count() <= MAX_TEXT_CHARS
        }
    }
}

fn unit(value: f64) -> bool {
    value.is_finite() && (0.0..=1.0).contains(&value)
}

/// Joins neighbouring moves in a batch unless a button is held.
pub(crate) fn join_moves(
    events: Vec<InputEvent>,
    initially_held: &BTreeSet<Button>,
) -> Vec<InputEvent> {
    let mut held = initially_held.clone();
    let mut out: Vec<InputEvent> = Vec::with_capacity(events.len());
    for event in events {
        match &event {
            InputEvent::Button { button, down, .. } => {
                if *down {
                    held.insert(*button);
                } else {
                    held.remove(button);
                }
                out.push(event);
            }
            InputEvent::Move { .. } if held.is_empty() => {
                if matches!(out.last(), Some(InputEvent::Move { .. })) {
                    out.pop();
                }
                out.push(event);
            }
            _ => out.push(event),
        }
    }
    out
}
