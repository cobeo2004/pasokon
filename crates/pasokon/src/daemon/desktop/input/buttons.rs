//! Mouse buttons and modifier keys with their desktop codes.

use cua_spacesd_client::pb;
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(inline)]
pub(crate) enum Button {
    Left,
    Middle,
    Right,
}

impl Button {
    pub(crate) fn code(self) -> i32 {
        match self {
            Self::Left => pb::MouseButton::Left as i32,
            Self::Middle => pb::MouseButton::Middle as i32,
            Self::Right => pb::MouseButton::Right as i32,
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Middle => "middle",
            Self::Right => "right",
        }
    }
}

#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(inline)]
pub(crate) enum Modifier {
    Ctrl,
    Alt,
    Shift,
    Meta,
}

impl Modifier {
    fn code(self) -> i32 {
        match self {
            Self::Ctrl => pb::Key::Control as i32,
            Self::Alt => pb::Key::Alt as i32,
            Self::Shift => pb::Key::Shift as i32,
            Self::Meta => pb::Key::Meta as i32,
        }
    }
}

pub(crate) fn modifiers(names: Option<&[Modifier]>) -> Vec<i32> {
    match names {
        Some(names) => names.iter().map(|name| (*name).code()).collect(),
        None => Vec::new(),
    }
}
