//! Pointer and keyboard request decoding for the fake front.
#![allow(dead_code)]

use super::decode::Fields;

#[derive(Clone, Debug, PartialEq)]
pub enum PointerCall {
    Click {
        x: Option<f64>,
        y: Option<f64>,
        button: u64,
        count: u64,
        modifiers: Vec<u64>,
    },
    Move {
        x: Option<f64>,
        y: Option<f64>,
    },
    Down {
        x: Option<f64>,
        y: Option<f64>,
        button: u64,
    },
    Up {
        x: Option<f64>,
        y: Option<f64>,
        button: u64,
    },
    Scroll {
        x: Option<f64>,
        y: Option<f64>,
        dx: f64,
        dy: f64,
        unit: u64,
    },
    Other,
}

fn point(fields: &Fields, field: u32) -> (Option<f64>, Option<f64>) {
    let Some(point) = fields.message(field) else {
        return (None, None);
    };
    (point.double(1), point.double(2))
}

pub fn decode_pointer(req: &[u8]) -> PointerCall {
    let fields = Fields::parse(req);
    if let Some(action) = fields.message(2) {
        let (x, y) = point(&action, 1);
        return PointerCall::Click {
            x,
            y,
            button: action.varint(2).unwrap_or(0),
            count: action.varint(3).unwrap_or(0),
            modifiers: action.values(4),
        };
    }
    if let Some(action) = fields.message(3) {
        let (x, y) = point(&action, 1);
        return PointerCall::Move { x, y };
    }
    if let Some(action) = fields.message(4) {
        let (x, y) = point(&action, 1);
        return PointerCall::Down {
            x,
            y,
            button: action.varint(2).unwrap_or(0),
        };
    }
    if let Some(action) = fields.message(5) {
        let (x, y) = point(&action, 1);
        return PointerCall::Up {
            x,
            y,
            button: action.varint(2).unwrap_or(0),
        };
    }
    if let Some(action) = fields.message(7) {
        let (x, y) = point(&action, 1);
        return PointerCall::Scroll {
            x,
            y,
            dx: action.double(2).unwrap_or(0.0),
            dy: action.double(3).unwrap_or(0.0),
            unit: action.varint(4).unwrap_or(0),
        };
    }
    PointerCall::Other
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyCall {
    Named(i32),
    Character(String),
}

pub fn decode_key_input(fields: &Fields) -> Option<KeyCall> {
    if let Some(named) = fields.varint(1) {
        return Some(KeyCall::Named(named as i32));
    }
    fields
        .bytes(2)
        .map(|b| KeyCall::Character(String::from_utf8_lossy(b).into_owned()))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyboardCall {
    Type {
        text: String,
        mode: u64,
    },
    Press {
        key: Option<KeyCall>,
        modifiers: Vec<KeyCall>,
        repeat: u64,
    },
    Hotkey {
        keys: Vec<KeyCall>,
    },
    Down {
        key: Option<KeyCall>,
    },
    Up {
        key: Option<KeyCall>,
    },
    Other,
}

impl KeyboardCall {
    pub fn uses(&self, wanted: &KeyCall) -> bool {
        match self {
            Self::Press { key, .. } | Self::Down { key } | Self::Up { key } => {
                key.as_ref() == Some(wanted)
            }
            Self::Hotkey { keys } => keys.contains(wanted),
            Self::Type { .. } | Self::Other => false,
        }
    }
}

pub fn decode_keyboard(req: &[u8]) -> KeyboardCall {
    let fields = Fields::parse(req);
    if let Some(action) = fields.message(2) {
        return KeyboardCall::Type {
            text: action
                .bytes(1)
                .map(|b| String::from_utf8_lossy(b).into_owned())
                .unwrap_or_default(),
            mode: action.varint(2).unwrap_or(0),
        };
    }
    if let Some(action) = fields.message(3) {
        return KeyboardCall::Press {
            key: action.message(1).and_then(|key| decode_key_input(&key)),
            modifiers: action
                .all_bytes(2)
                .into_iter()
                .filter_map(|bytes| decode_key_input(&Fields::parse(bytes)))
                .collect(),
            repeat: action.varint(3).unwrap_or(0),
        };
    }
    if let Some(action) = fields.message(4) {
        return KeyboardCall::Hotkey {
            keys: action
                .all_bytes(1)
                .into_iter()
                .filter_map(|bytes| decode_key_input(&Fields::parse(bytes)))
                .collect(),
        };
    }
    if let Some(action) = fields.message(5) {
        return KeyboardCall::Down {
            key: action.message(1).and_then(|key| decode_key_input(&key)),
        };
    }
    if let Some(action) = fields.message(6) {
        return KeyboardCall::Up {
            key: action.message(1).and_then(|key| decode_key_input(&key)),
        };
    }
    KeyboardCall::Other
}
