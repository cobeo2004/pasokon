//! KeyboardEvent key and code to a Cua KeyInput.

use cua_spacesd_client::pb;

const FUNCTION_KEYS: [pb::Key; 21] = [
    pb::Key::F1,
    pb::Key::F2,
    pb::Key::F3,
    pb::Key::F4,
    pb::Key::F5,
    pb::Key::F6,
    pb::Key::F7,
    pb::Key::F8,
    pb::Key::F9,
    pb::Key::F10,
    pb::Key::F11,
    pb::Key::F12,
    pb::Key::F13,
    pb::Key::F14,
    pb::Key::F15,
    pb::Key::F16,
    pb::Key::F17,
    pb::Key::F18,
    pb::Key::F19,
    pb::Key::F20,
    pb::Key::F21,
];

/// Maps one key event to the key Cua should press, if any.
pub(crate) fn key_input(key: &str, code: &str) -> Option<pb::KeyInput> {
    if let Some(named_key) = by_code(code) {
        return Some(named(named_key));
    }
    if let Some(named_key) = by_key(key) {
        return Some(named(named_key));
    }
    let mut chars = key.chars();
    match (chars.next(), chars.next()) {
        (Some(character), None) => Some(pb::KeyInput {
            key: Some(pb::key_input::Key::Character(character.to_string())),
        }),
        _ => None,
    }
}

fn by_code(code: &str) -> Option<pb::Key> {
    match code {
        "ShiftLeft" => Some(pb::Key::Shift),
        "ShiftRight" => Some(pb::Key::ShiftRight),
        "ControlLeft" => Some(pb::Key::Control),
        "ControlRight" => Some(pb::Key::ControlRight),
        "AltLeft" => Some(pb::Key::Alt),
        "AltRight" | "AltGraph" => Some(pb::Key::AltRight),
        "MetaLeft" => Some(pb::Key::Meta),
        "MetaRight" => Some(pb::Key::MetaRight),
        _ => None,
    }
}

fn by_key(key: &str) -> Option<pb::Key> {
    let named = match key {
        "Enter" => pb::Key::Enter,
        "Tab" => pb::Key::Tab,
        "Backspace" => pb::Key::Backspace,
        "Delete" => pb::Key::Delete,
        "Escape" => pb::Key::Escape,
        "Insert" => pb::Key::Insert,
        "Home" => pb::Key::Home,
        "End" => pb::Key::End,
        "PageUp" => pb::Key::PageUp,
        "PageDown" => pb::Key::PageDown,
        "ArrowUp" => pb::Key::ArrowUp,
        "ArrowDown" => pb::Key::ArrowDown,
        "ArrowLeft" => pb::Key::ArrowLeft,
        "ArrowRight" => pb::Key::ArrowRight,
        "ContextMenu" => pb::Key::ContextMenu,
        "Help" => pb::Key::Help,
        "CapsLock" => pb::Key::CapsLock,
        "PrintScreen" => pb::Key::PrintScreen,
        " " => pb::Key::Space,
        _ => return function_key(key),
    };
    Some(named)
}

fn function_key(key: &str) -> Option<pb::Key> {
    let number = key.strip_prefix('F')?.parse::<usize>().ok()?;
    if !(1..=FUNCTION_KEYS.len()).contains(&number) {
        return None;
    }
    FUNCTION_KEYS.get(number - 1).copied()
}

fn named(key: pb::Key) -> pb::KeyInput {
    pb::KeyInput {
        key: Some(pb::key_input::Key::Named(key as i32)),
    }
}
