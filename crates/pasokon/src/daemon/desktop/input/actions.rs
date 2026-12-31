//! Input actions and what each presses or releases.

use cua_spacesd_client::pb;
use cua_spacesd_client::pb::keyboard_request::Action as KeyboardAction;
use cua_spacesd_client::pb::pointer_request::Action as PointerAction;

#[derive(Clone)]
pub(crate) enum Input {
    Pointer(PointerAction),
    Keyboard(KeyboardAction),
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Held {
    Button(i32),
    Key(pb::KeyInput),
}

pub(super) fn changes(input: &Input) -> (Vec<Held>, Vec<Held>) {
    match input {
        Input::Pointer(PointerAction::Click(click)) => {
            let mut keys: Vec<Held> = keys(&click.modifiers);
            keys.push(Held::Button(button_code(click.button)));
            (keys.clone(), keys)
        }
        Input::Pointer(PointerAction::Down(down)) => {
            (vec![Held::Button(button_code(down.button))], Vec::new())
        }
        Input::Pointer(PointerAction::Up(up)) => {
            (Vec::new(), vec![Held::Button(button_code(up.button))])
        }
        Input::Keyboard(KeyboardAction::Press(press)) => {
            let mut keys = keys(&press.modifiers);
            if let Some(key) = &press.key {
                keys.push(Held::Key(key.clone()));
            }
            (keys.clone(), keys)
        }
        Input::Keyboard(KeyboardAction::Hotkey(hotkey)) => {
            let keys: Vec<Held> = hotkey.keys.iter().cloned().map(Held::Key).collect();
            (keys.clone(), keys)
        }
        Input::Keyboard(KeyboardAction::Down(down)) => match &down.key {
            Some(key) => (vec![Held::Key(key.clone())], Vec::new()),
            None => (Vec::new(), Vec::new()),
        },
        Input::Keyboard(KeyboardAction::Up(up)) => match &up.key {
            Some(key) => (Vec::new(), vec![Held::Key(key.clone())]),
            None => (Vec::new(), Vec::new()),
        },
        _ => (Vec::new(), Vec::new()),
    }
}

fn keys(codes: &[i32]) -> Vec<Held> {
    codes.iter().map(|key| Held::Key(named(*key))).collect()
}

pub(crate) fn named(key: i32) -> pb::KeyInput {
    pb::KeyInput {
        key: Some(pb::key_input::Key::Named(key)),
    }
}

fn button_code(button: i32) -> i32 {
    if button == 0 {
        pb::MouseButton::Left as i32
    } else {
        button
    }
}
