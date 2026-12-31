//! What pasokon has pressed and not lifted per Space, and lifting it.

use std::collections::BTreeMap;
use std::sync::Mutex;

use cua_spacesd_client::pb;
use pasokon_core::{CoreError, SpaceId};

use super::super::connection::Connection;
use super::actions::{Held, named};

/// One held-press list per Space; it outlives dropped connections.
#[derive(Default)]
pub(crate) struct HeldRecord {
    spaces: Mutex<BTreeMap<SpaceId, Vec<Held>>>,
}

impl HeldRecord {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn add(&self, space: SpaceId, item: Held) {
        let mut guard = self.lock();
        let list = guard.entry(space).or_default();
        if let Some(index) = list.iter().position(|existing| existing == &item) {
            list.remove(index);
        }
        list.push(item);
    }

    pub(crate) fn remove(&self, space: SpaceId, item: &Held) {
        let mut guard = self.lock();
        if let Some(list) = guard.get_mut(&space)
            && let Some(index) = list.iter().rposition(|existing| existing == item)
        {
            list.remove(index);
        }
    }

    pub(crate) fn snapshot(&self, space: SpaceId) -> Vec<Held> {
        self.lock().get(&space).cloned().unwrap_or_default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<SpaceId, Vec<Held>>> {
        match self.spaces.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}

/// Lifts everything in the record, newest first, then the base buttons and modifiers.
pub(crate) async fn lift_all(
    connection: &Connection,
    record: &HeldRecord,
    except: &[Held],
) -> Result<(), CoreError> {
    lift_all_until(connection, record, except, || None).await
}

/// The same as `lift_all`, stopping early when `stop` asks for an error.
pub(crate) async fn lift_all_until<F>(
    connection: &Connection,
    record: &HeldRecord,
    except: &[Held],
    stop: F,
) -> Result<(), CoreError>
where
    F: Fn() -> Option<CoreError>,
{
    let space = connection.space_id();
    let limit = connection.timeouts().request;
    let recorded: Vec<Held> = record.snapshot(space).into_iter().rev().collect();
    let mut lifted: Vec<Held> = Vec::new();
    for item in recorded {
        if except.contains(&item) {
            continue;
        }
        if let Some(error) = stop() {
            return Err(error);
        }
        send_up(connection, &item, limit).await?;
        record.remove(space, &item);
        lifted.push(item);
    }
    let mut base = Vec::with_capacity(7);
    for button in [
        pb::MouseButton::Left,
        pb::MouseButton::Middle,
        pb::MouseButton::Right,
    ] {
        base.push(Held::Button(button as i32));
    }
    for key in [
        pb::Key::Shift,
        pb::Key::Control,
        pb::Key::Alt,
        pb::Key::Meta,
    ] {
        base.push(Held::Key(named(key as i32)));
    }
    for item in base {
        if except.contains(&item) || lifted.contains(&item) {
            continue;
        }
        if let Some(error) = stop() {
            return Err(error);
        }
        send_up(connection, &item, limit).await?;
    }
    Ok(())
}

async fn send_up(
    connection: &Connection,
    item: &Held,
    limit: std::time::Duration,
) -> Result<(), CoreError> {
    match item {
        Held::Button(button) => {
            let action = pb::pointer_request::Action::Up(pb::PointerUp {
                position: None,
                button: *button,
            });
            connection
                .request(limit, || connection.client().pointer(None, action))
                .await
                .map(|_| ())
        }
        Held::Key(key) => {
            let action = pb::keyboard_request::Action::Up(pb::KeyboardUp {
                key: Some(key.clone()),
            });
            connection
                .request(limit, || connection.client().keyboard(None, action))
                .await
                .map(|_| ())
        }
    }
}
