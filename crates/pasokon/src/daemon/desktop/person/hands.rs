//! What a person holds and sending their events.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use cua_spacesd_client::Error as ClientError;
use cua_spacesd_client::pb;
use cua_spacesd_client::pb::keyboard_request::Action as KeyboardAction;
use cua_spacesd_client::pb::pointer_request::Action as PointerAction;
use pasokon_core::CoreError;

use super::super::connection::Connection;
use super::super::input::Held;
use super::super::look::screen::primary_size;
use super::allowed::{Allowed, Refused};
use super::events::{Button, InputEvent};
use super::keys;
use super::scroll::ScrollState;

const SCREEN_TTL: Duration = Duration::from_secs(5);

/// One person's held input and cached state on a Space.
pub(crate) struct PersonHands {
    pub(crate) epoch: Option<u64>,
    pub(crate) keys: BTreeMap<String, pb::KeyInput>,
    pub(crate) buttons: BTreeSet<Button>,
    pub(crate) scroll: ScrollState,
    pub(crate) screen: Option<(f64, f64, tokio::time::Instant)>,
    pub(crate) owed: bool,
}

impl PersonHands {
    pub(crate) fn new() -> Self {
        Self {
            epoch: None,
            keys: BTreeMap::new(),
            buttons: BTreeSet::new(),
            scroll: ScrollState::new(),
            screen: None,
            owed: false,
        }
    }

    pub(crate) fn except(&self) -> Vec<Held> {
        let mut items: Vec<Held> = self
            .keys
            .values()
            .map(|key| Held::Key(key.clone()))
            .collect();
        for button in &self.buttons {
            items.push(Held::Button(button.mouse_code()));
        }
        items
    }

    pub(crate) fn clear_held(&mut self) {
        self.keys.clear();
        self.buttons.clear();
        self.scroll.clear();
        self.owed = false;
    }
}

pub(crate) async fn send_event(
    person: &mut PersonHands,
    connection: &Connection,
    allowed: Allowed<'_>,
    event: InputEvent,
) -> Result<(), Refused> {
    match event {
        InputEvent::Move { x, y, .. } => {
            let position = point(person, connection, x, y).await?;
            allowed()?;
            let action = PointerAction::Move(pb::PointerMove {
                position: Some(position),
                duration: None,
            });
            Ok(send_pointer(connection, action).await?)
        }
        InputEvent::Button {
            button, down, x, y, ..
        } => {
            let position = point(person, connection, x, y).await?;
            allowed()?;
            let code = button.mouse_code();
            let held = Held::Button(code);
            let record = connection.connections().held();
            if down {
                person.buttons.insert(button);
                record.add(connection.space_id(), held.clone());
            }
            let action = if down {
                PointerAction::Down(pb::PointerDown {
                    position: Some(position),
                    button: code,
                })
            } else {
                PointerAction::Up(pb::PointerUp {
                    position: Some(position),
                    button: code,
                })
            };
            send_pointer(connection, action).await?;
            if !down {
                person.buttons.remove(&button);
                record.remove(connection.space_id(), &held);
            }
            Ok(())
        }
        InputEvent::Scroll { x, y, dx, dy, .. } => {
            let lines = person.scroll.add(dx, dy);
            if lines.dx == 0.0 && lines.dy == 0.0 {
                return Ok(());
            }
            let position = point(person, connection, x, y).await?;
            allowed()?;
            let action = PointerAction::Scroll(pb::PointerScroll {
                position: Some(position),
                delta_x: lines.dx,
                delta_y: lines.dy,
                unit: pb::ScrollUnit::Line as i32,
            });
            Ok(send_pointer(connection, action).await?)
        }
        InputEvent::Key {
            key,
            code,
            down,
            repeat,
            ..
        } => key_event(person, connection, allowed, &key, &code, down, repeat).await,
    }
}

async fn key_event(
    person: &mut PersonHands,
    connection: &Connection,
    allowed: Allowed<'_>,
    key: &str,
    code: &str,
    down: bool,
    repeat: bool,
) -> Result<(), Refused> {
    let record = connection.connections().held();
    let space = connection.space_id();
    if !down {
        let Some(stored) = person.keys.get(code).cloned() else {
            return Ok(());
        };
        let action = KeyboardAction::Up(pb::KeyboardUp {
            key: Some(stored.clone()),
        });
        send_keyboard(connection, action).await?;
        person.keys.remove(code);
        record.remove(space, &Held::Key(stored));
        return Ok(());
    }
    if repeat && person.keys.contains_key(code) {
        return Ok(());
    }
    let Some(input) = keys::key_input(key, code) else {
        return Ok(());
    };
    let character = match &input.key {
        Some(pb::key_input::Key::Character(text)) => Some(text.clone()),
        _ => None,
    };
    person.keys.insert(code.to_string(), input.clone());
    record.add(space, Held::Key(input.clone()));
    let action = KeyboardAction::Down(pb::KeyboardDown {
        key: Some(input.clone()),
    });
    match send_keyboard_raw(connection, action).await {
        Ok(()) => Ok(()),
        Err(ClientError::DeliveryFailed(_)) if character.is_some() => {
            person.keys.remove(code);
            record.remove(space, &Held::Key(input));
            allowed()?;
            let text = character.unwrap_or_default();
            let action = KeyboardAction::Type(pb::KeyboardType {
                text,
                mode: pb::TextEntryMode::Keystrokes as i32,
                delay: None,
            });
            Ok(send_keyboard(connection, action).await?)
        }
        Err(error) => Err(connection.fail(error).into()),
    }
}

async fn point(
    person: &mut PersonHands,
    connection: &Connection,
    x: f64,
    y: f64,
) -> Result<pb::Point, CoreError> {
    let now = tokio::time::Instant::now();
    let (width, height) = match person.screen {
        Some((width, height, at)) if now.saturating_duration_since(at) < SCREEN_TTL => {
            (width, height)
        }
        _ => {
            let (width, height) = primary_size(connection).await?;
            person.screen = Some((width, height, now));
            (width, height)
        }
    };
    Ok(pb::Point {
        x: (x * width).min((width - 1.0).max(0.0)),
        y: (y * height).min((height - 1.0).max(0.0)),
    })
}

async fn send_pointer(connection: &Connection, action: PointerAction) -> Result<(), CoreError> {
    let limit = connection.timeouts().request;
    connection
        .request(limit, || connection.client().pointer(None, action))
        .await
        .map(|_| ())
}

async fn send_keyboard(connection: &Connection, action: KeyboardAction) -> Result<(), CoreError> {
    let limit = connection.timeouts().request;
    connection
        .request(limit, || connection.client().keyboard(None, action))
        .await
        .map(|_| ())
}

async fn send_keyboard_raw(
    connection: &Connection,
    action: KeyboardAction,
) -> Result<(), ClientError> {
    let limit = connection.timeouts().request;
    connection
        .request_client(limit, || connection.client().keyboard(None, action))
        .await
        .map(|_| ())
}
