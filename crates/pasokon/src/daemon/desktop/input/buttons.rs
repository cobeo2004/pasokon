//! Mouse buttons and modifier keys with their desktop codes.

use cua_spacesd_client::pb;
use schemars::JsonSchema;
use serde::de::Error as _;
use serde::{Deserialize, Deserializer};

#[derive(Clone, Copy, JsonSchema)]
#[schemars(rename_all = "lowercase", inline)]
pub(crate) enum Button {
    Left,
    Middle,
    Right,
}

impl<'de> Deserialize<'de> for Button {
    /// Reads only a plain string: a derived enum also accepts an object such as {"left": null}.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match String::deserialize(deserializer)?.as_str() {
            "left" => Ok(Self::Left),
            "middle" => Ok(Self::Middle),
            "right" => Ok(Self::Right),
            _ => Err(D::Error::custom("unknown name")),
        }
    }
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

#[derive(Clone, Copy, JsonSchema)]
#[schemars(rename_all = "lowercase", inline)]
pub(crate) enum Modifier {
    Ctrl,
    Alt,
    Shift,
    Meta,
}

impl<'de> Deserialize<'de> for Modifier {
    /// Reads only a plain string: a derived enum also accepts an object such as {"ctrl": null}.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match String::deserialize(deserializer)?.as_str() {
            "ctrl" => Ok(Self::Ctrl),
            "alt" => Ok(Self::Alt),
            "shift" => Ok(Self::Shift),
            "meta" => Ok(Self::Meta),
            _ => Err(D::Error::custom("unknown name")),
        }
    }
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
