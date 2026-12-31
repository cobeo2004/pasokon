use cua_spacesd_client::pb;
use serde_json::json;

use super::input::lived;
use crate::support::input_decode::{KeyCall, KeyboardCall};

#[tokio::test]
async fn key_groups_up_after_shift_and_repeat() {
    let live = lived().await;
    let h = &live.harness;
    let response = h
        .input(
            &live.viewer_id,
            live.epoch,
            json!([{"kind": "move", "x": 0.0, "y": 0.0, "mods": []}]),
        )
        .await;
    assert_eq!(response.status, 200);
    let before = h.front.state.keyboards.lock().unwrap().len();
    let mut events = Vec::new();
    for (key, code) in [
        ("Shift", "ShiftLeft"),
        ("Shift", "ShiftRight"),
        ("Control", "ControlLeft"),
        ("Control", "ControlRight"),
        ("Alt", "AltLeft"),
        ("Alt", "AltRight"),
        ("AltGraph", "AltGraph"),
        ("Meta", "MetaLeft"),
        ("Meta", "MetaRight"),
    ] {
        events
            .push(json!({"kind":"key","key":key,"code":code,"down":true,"repeat":false,"mods":[]}));
        events.push(
            json!({"kind":"key","key":key,"code":code,"down":false,"repeat":false,"mods":[]}),
        );
    }
    for (key, _) in [
        ("Enter", 0),
        ("Tab", 0),
        ("Backspace", 0),
        ("Delete", 0),
        ("Escape", 0),
        ("Insert", 0),
        ("Home", 0),
        ("End", 0),
        ("PageUp", 0),
        ("PageDown", 0),
        ("ArrowUp", 0),
        ("ArrowDown", 0),
        ("ArrowLeft", 0),
        ("ArrowRight", 0),
        ("ContextMenu", 0),
        ("Help", 0),
        ("CapsLock", 0),
        ("F1", 0),
        ("F21", 0),
        (" ", 0),
        ("a", 0),
    ] {
        events.push(
            json!({"kind":"key","key":key,"code":"Unused","down":true,"repeat":false,"mods":[]}),
        );
        events.push(
            json!({"kind":"key","key":key,"code":"Unused","down":false,"repeat":false,"mods":[]}),
        );
    }
    let response = h
        .input(
            &live.viewer_id,
            live.epoch,
            serde_json::Value::Array(events),
        )
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    let keyboards = h.front.state.keyboards.lock().unwrap().clone();
    let fresh = &keyboards[before..];
    let named = |value: i32| KeyCall::Named(value);
    let expected_named = [
        pb::Key::Shift as i32,
        pb::Key::ShiftRight as i32,
        pb::Key::Control as i32,
        pb::Key::ControlRight as i32,
        pb::Key::Alt as i32,
        pb::Key::AltRight as i32,
        pb::Key::AltRight as i32,
        pb::Key::Meta as i32,
        pb::Key::MetaRight as i32,
        pb::Key::Enter as i32,
        pb::Key::Tab as i32,
        pb::Key::Backspace as i32,
        pb::Key::Delete as i32,
        pb::Key::Escape as i32,
        pb::Key::Insert as i32,
        pb::Key::Home as i32,
        pb::Key::End as i32,
        pb::Key::PageUp as i32,
        pb::Key::PageDown as i32,
        pb::Key::ArrowUp as i32,
        pb::Key::ArrowDown as i32,
        pb::Key::ArrowLeft as i32,
        pb::Key::ArrowRight as i32,
        pb::Key::ContextMenu as i32,
        pb::Key::Help as i32,
        pb::Key::CapsLock as i32,
        pb::Key::F1 as i32,
        pb::Key::F21 as i32,
        pb::Key::Space as i32,
    ];
    let mut expected = Vec::new();
    for value in expected_named {
        expected.push(KeyboardCall::Down {
            key: Some(named(value)),
        });
        expected.push(KeyboardCall::Up {
            key: Some(named(value)),
        });
    }
    expected.push(KeyboardCall::Down {
        key: Some(KeyCall::Character("a".to_string())),
    });
    expected.push(KeyboardCall::Up {
        key: Some(KeyCall::Character("a".to_string())),
    });
    assert_eq!(fresh, expected.as_slice());

    let before_ignored = h.front.state.keyboards.lock().unwrap().len();
    let response = h
        .input(
            &live.viewer_id,
            live.epoch,
            json!([
                {"kind":"key","key":"Dead","code":"Dead","down":true,"repeat":false,"mods":[]},
                {"kind":"key","key":"Dead","code":"Dead","down":false,"repeat":false,"mods":[]},
                {"kind":"key","key":"Process","code":"Process","down":true,"repeat":false,"mods":[]},
                {"kind":"key","key":"Process","code":"Process","down":false,"repeat":false,"mods":[]},
                {"kind":"key","key":"Unidentified","code":"","down":true,"repeat":false,"mods":[]},
                {"kind":"key","key":"Unidentified","code":"","down":false,"repeat":false,"mods":[]},
                {"kind":"key","key":"MediaPlayPause","code":"MediaPlayPause","down":true,"repeat":false,"mods":[]},
                {"kind":"key","key":"MediaPlayPause","code":"MediaPlayPause","down":false,"repeat":false,"mods":[]},
            ]),
        )
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    assert_eq!(
        h.front.state.keyboards.lock().unwrap().len(),
        before_ignored
    );

    let before = h.front.state.keyboards.lock().unwrap().len();
    let response = h
        .input(
            &live.viewer_id,
            live.epoch,
            json!([
                {"kind":"key","key":"Shift","code":"ShiftLeft","down":true,"repeat":false,"mods":[]},
                {"kind":"key","key":"A","code":"KeyA","down":true,"repeat":false,"mods":[]},
                {"kind":"key","key":"Shift","code":"ShiftLeft","down":false,"repeat":false,"mods":[]},
                {"kind":"key","key":"a","code":"KeyA","down":false,"repeat":false,"mods":[]},
                {"kind":"key","key":"b","code":"KeyB","down":true,"repeat":false,"mods":[]},
                {"kind":"key","key":"b","code":"KeyB","down":true,"repeat":true,"mods":[]},
                {"kind":"key","key":"b","code":"KeyB","down":false,"repeat":false,"mods":[]},
            ]),
        )
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    let keyboards = h.front.state.keyboards.lock().unwrap().clone();
    let fresh = &keyboards[before..];
    assert_eq!(
        fresh,
        &[
            KeyboardCall::Down {
                key: Some(named(pb::Key::Shift as i32))
            },
            KeyboardCall::Down {
                key: Some(KeyCall::Character("A".to_string()))
            },
            KeyboardCall::Up {
                key: Some(named(pb::Key::Shift as i32))
            },
            KeyboardCall::Up {
                key: Some(KeyCall::Character("A".to_string()))
            },
            KeyboardCall::Down {
                key: Some(KeyCall::Character("b".to_string()))
            },
            KeyboardCall::Up {
                key: Some(KeyCall::Character("b".to_string()))
            },
        ]
    );
    drop(live.stream);
}

#[tokio::test]
async fn refused_character_down_is_typed_once_and_holds_nothing() {
    let live = lived().await;
    let h = &live.harness;
    let response = h
        .input(
            &live.viewer_id,
            live.epoch,
            json!([{"kind":"move","x":0.0,"y":0.0,"mods":[]}]),
        )
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    let before = h.front.state.keyboards.lock().unwrap().len();
    h.front.state.fail_next_keyboard_delivery();
    let response = h
        .input(
            &live.viewer_id,
            live.epoch,
            json!([
                {"kind":"key","key":"é","code":"KeyE","down":true,"repeat":false,"mods":[]},
                {"kind":"key","key":"é","code":"KeyE","down":false,"repeat":false,"mods":[]},
            ]),
        )
        .await;
    assert_eq!(response.status, 200, "body: {}", response.text());
    let keyboards = h.front.state.keyboards.lock().unwrap().clone();
    let fresh = &keyboards[before..];
    assert_eq!(
        fresh,
        &[
            KeyboardCall::Down {
                key: Some(KeyCall::Character("é".to_string()))
            },
            KeyboardCall::Type {
                text: "é".to_string(),
                mode: 1
            },
        ]
    );
    drop(live.stream);
    h.front
        .state
        .wait(|state| (!state.closes.lock().unwrap().is_empty()).then_some(()))
        .await;
    let keyboards = h.front.state.keyboards.lock().unwrap().clone();
    assert!(
        !keyboards.iter().any(|call| matches!(
            call,
            KeyboardCall::Up {
                key: Some(KeyCall::Character(text))
            } if text == "é"
        )),
        "a refused character is not held"
    );
}
