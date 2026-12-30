//! Held input tracking, step execution and release for one call.

use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard};

use cua_spacesd_client::pb;
use cua_spacesd_client::pb::keyboard_request::Action as KeyboardAction;
use cua_spacesd_client::pb::pointer_request::Action as PointerAction;
use pasokon_core::{CallKind, CoreError, ErrorCode, SpaceId};
use tokio_util::sync::CancellationToken;

use super::super::connections::{Call, Connection};
use super::super::errors;

#[derive(Clone)]
pub(crate) enum Input {
    Pointer(PointerAction),
    Keyboard(KeyboardAction),
}

#[derive(Clone, PartialEq, Eq)]
enum Held {
    Button(i32),
    Key(pb::KeyInput),
}

#[derive(Clone)]
pub(crate) struct Hands {
    connection: Connection,
    cancelled: CancellationToken,
    caller_gone: CancellationToken,
    held: Arc<tokio::sync::Mutex<Vec<Held>>>,
}

impl Hands {
    pub(crate) fn new(
        connection: Connection,
        cancelled: CancellationToken,
        caller_gone: CancellationToken,
    ) -> Self {
        Self {
            connection,
            cancelled,
            caller_gone,
            held: Arc::new(tokio::sync::Mutex::new(Vec::new())),
        }
    }

    pub(crate) async fn step(&self, input: Input) -> Result<(), CoreError> {
        if self.refused() {
            return Err(self.refused_error());
        }
        let hands = self.clone();
        match tokio::spawn(async move { hands.step_inner(input).await }).await {
            Ok(result) => result,
            Err(_) => Err(errors::desktop_failed()),
        }
    }

    pub(crate) async fn release(&self) {
        let hands = self.clone();
        let join = tokio::spawn(async move { hands.release_inner().await });
        let abort = AbortOnDrop::new(&join);
        let _ = join.await;
        abort.disarm();
    }

    fn refused(&self) -> bool {
        self.cancelled.is_cancelled() || self.caller_gone.is_cancelled()
    }

    fn refused_error(&self) -> CoreError {
        if self.caller_gone.is_cancelled() {
            CoreError::new(ErrorCode::BackendFailed, "The caller went away.")
        } else {
            CoreError::new(ErrorCode::SpaceNotRunning, "The call was cancelled.")
        }
    }

    async fn step_inner(&self, input: Input) -> Result<(), CoreError> {
        let mut held = self.held.lock().await;
        if self.refused() {
            return Err(self.refused_error());
        }
        if self.connection.needs_reset() {
            self.reset().await?;
            self.connection.reset_done();
        }
        let (presses, releases) = changes(&input);
        for item in presses {
            if !held.contains(&item) {
                held.push(item);
            }
        }
        self.send(&input).await?;
        for item in releases {
            held.retain(|existing| existing != &item);
        }
        Ok(())
    }

    async fn reset(&self) -> Result<(), CoreError> {
        for button in [
            pb::MouseButton::Left,
            pb::MouseButton::Middle,
            pb::MouseButton::Right,
        ] {
            let action = PointerAction::Up(pb::PointerUp {
                position: None,
                button: button as i32,
            });
            let result = self.connection.client().pointer(None, action).await;
            result.map_err(|error| self.connection.fail(error))?;
        }
        for key in [
            pb::Key::Shift,
            pb::Key::Control,
            pb::Key::Alt,
            pb::Key::Meta,
        ] {
            let action = KeyboardAction::Up(pb::KeyboardUp {
                key: Some(named(key as i32)),
            });
            let result = self.connection.client().keyboard(None, action).await;
            result.map_err(|error| self.connection.fail(error))?;
        }
        Ok(())
    }

    async fn send(&self, input: &Input) -> Result<(), CoreError> {
        let result = match input {
            Input::Pointer(action) => self
                .connection
                .client()
                .pointer(None, action.clone())
                .await
                .map(|_| ()),
            Input::Keyboard(action) => self
                .connection
                .client()
                .keyboard(None, action.clone())
                .await
                .map(|_| ()),
        };
        result.map_err(|error| self.connection.fail(error))
    }

    async fn release_inner(&self) {
        let mut held = self.held.lock().await;
        let current = held.clone();
        let mut failed = false;
        for item in current.into_iter().rev() {
            let result = match &item {
                Held::Button(button) => {
                    let action = PointerAction::Up(pb::PointerUp {
                        position: None,
                        button: *button,
                    });
                    self.connection
                        .client()
                        .pointer(None, action)
                        .await
                        .map(|_| ())
                        .map_err(|error| self.connection.fail(error))
                }
                Held::Key(key) => {
                    let action = KeyboardAction::Up(pb::KeyboardUp {
                        key: Some(key.clone()),
                    });
                    self.connection
                        .client()
                        .keyboard(None, action)
                        .await
                        .map(|_| ())
                        .map_err(|error| self.connection.fail(error))
                }
            };
            match result {
                Ok(()) => {
                    if let Some(index) = held.iter().rposition(|existing| existing == &item) {
                        held.remove(index);
                    }
                }
                Err(_) => failed = true,
            }
        }
        if failed {
            self.connection.require_reset();
        }
    }
}

pub(crate) async fn input_call<T, F, Fut>(
    call: &Call,
    id: SpaceId,
    work: F,
) -> Result<T, CoreError>
where
    F: FnOnce(Arc<Hands>) -> Fut,
    Fut: Future<Output = Result<T, CoreError>>,
{
    let slot: Arc<Mutex<Option<Arc<Hands>>>> = Arc::new(Mutex::new(None));
    let release_slot = Arc::clone(&slot);
    let release = async move {
        let hands = {
            let guard = lock_slot(&release_slot);
            guard.clone()
        };
        if let Some(hands) = hands {
            hands.release().await;
        }
    };
    let hub = Arc::clone(&call.hub);
    let connections = Arc::clone(&call.connections);
    let agent = call.agent.clone();
    let caller_gone = call.caller_gone.clone();
    hub.run_call_with_release(
        id,
        agent,
        CallKind::Change,
        move |context| {
            let connections = Arc::clone(&connections);
            let caller_gone = caller_gone.clone();
            let work_slot = Arc::clone(&slot);
            async move {
                let connection = connections.acquire(id).await?;
                let hands = Arc::new(Hands::new(
                    connection,
                    context.cancelled.clone(),
                    caller_gone,
                ));
                {
                    let mut guard = lock_slot(&work_slot);
                    *guard = Some(Arc::clone(&hands));
                }
                let result = work(Arc::clone(&hands)).await;
                hands.release().await;
                result
            }
        },
        release,
    )
    .await
}

struct AbortOnDrop(Option<tokio::task::AbortHandle>);

impl AbortOnDrop {
    fn new(handle: &tokio::task::JoinHandle<()>) -> Self {
        Self(Some(handle.abort_handle()))
    }

    fn disarm(mut self) {
        self.0 = None;
    }
}

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        if let Some(handle) = self.0.take() {
            handle.abort();
        }
    }
}

fn lock_slot<T>(slot: &Mutex<T>) -> MutexGuard<'_, T> {
    match slot.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

fn changes(input: &Input) -> (Vec<Held>, Vec<Held>) {
    match input {
        Input::Pointer(PointerAction::Click(click)) => {
            let mut items: Vec<Held> = click
                .modifiers
                .iter()
                .map(|key| Held::Key(named(*key)))
                .collect();
            items.push(Held::Button(button_code(click.button)));
            (items.clone(), items)
        }
        Input::Pointer(PointerAction::Down(down)) => (
            vec![Held::Button(button_code(down.button))],
            Vec::new(),
        ),
        Input::Pointer(PointerAction::Up(up)) => (
            Vec::new(),
            vec![Held::Button(button_code(up.button))],
        ),
        Input::Keyboard(KeyboardAction::Press(press)) => {
            let mut items: Vec<Held> = press
                .modifiers
                .iter()
                .map(|key| Held::Key(named(*key)))
                .collect();
            if let Some(key) = &press.key {
                items.push(Held::Key(key.clone()));
            }
            (items.clone(), items)
        }
        Input::Keyboard(KeyboardAction::Hotkey(hotkey)) => {
            let items: Vec<Held> = hotkey
                .keys
                .iter()
                .cloned()
                .map(Held::Key)
                .collect();
            (items.clone(), items)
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

pub(crate) fn named(key: i32) -> pb::KeyInput {
    pb::KeyInput {
        key: Some(pb::key_input::Key::Named(key)),
    }
}

pub(crate) fn modifiers(names: Option<&Vec<String>>) -> Result<Vec<i32>, CoreError> {
    let mut keys = Vec::new();
    if let Some(names) = names {
        for name in names {
            let key = match name.as_str() {
                "ctrl" => pb::Key::Control,
                "alt" => pb::Key::Alt,
                "shift" => pb::Key::Shift,
                "meta" => pb::Key::Meta,
                _ => return Err(errors::invalid_input()),
            };
            keys.push(key as i32);
        }
    }
    Ok(keys)
}

fn button_code(button: i32) -> i32 {
    if button == 0 {
        pb::MouseButton::Left as i32
    } else {
        button
    }
}
