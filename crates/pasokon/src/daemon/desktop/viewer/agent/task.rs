//! The viewer's agent-action task: places, sequence, takeover and the budget.

use std::sync::Arc;
use std::time::Duration;

use pasokon_core::SpaceId;
use tokio::sync::mpsc;
use tokio::sync::mpsc::error::TrySendError;
use tokio::time::Instant;

use super::super::super::connection::Connection;
use super::super::super::look::screen::primary_size;
use super::super::record;
use super::super::registry::ViewerRegistry;
use super::action::{ActionOut, Kind, Shown, now_ms};
use crate::daemon::Hub;

const SCREEN_TTL: Duration = Duration::from_secs(5);
const SCREEN_WAIT: Duration = Duration::from_secs(1);

enum Trigger {
    Changed(u64),
    Action(Option<Shown>),
    Gone,
}

#[derive(Default)]
struct Screen {
    known: Option<(f64, f64)>,
    next_at: Option<Instant>,
}

impl Screen {
    async fn get(&mut self, connection: &Connection) -> Option<(f64, f64)> {
        let now = Instant::now();
        if self.next_at.is_some_and(|at| now < at) {
            return self.known;
        }
        let fetched = tokio::time::timeout(SCREEN_WAIT, primary_size(connection)).await;
        self.known = match fetched {
            Ok(Ok((width, height))) if valid_size(width, height) => Some((width, height)),
            _ => None,
        };
        self.next_at = Some(Instant::now() + SCREEN_TTL);
        self.known
    }
}

fn valid_size(width: f64, height: f64) -> bool {
    width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0
}

fn normalize(size: Option<(f64, f64)>, x: f64, y: f64) -> Option<(f64, f64)> {
    if !x.is_finite() || !y.is_finite() {
        return None;
    }
    let (width, height) = size?;
    if !valid_size(width, height) {
        return None;
    }
    let nx = x / width;
    let ny = y / height;
    if !nx.is_finite() || !ny.is_finite() {
        return None;
    }
    Some((nx.clamp(0.0, 1.0), ny.clamp(0.0, 1.0)))
}

fn places(
    shown: &Shown,
    size: Option<(f64, f64)>,
    last: &mut Option<(f64, f64)>,
) -> (Option<(f64, f64)>, Option<(f64, f64)>) {
    let place = match shown.at {
        Some((x, y)) => {
            let place = normalize(size, x, y);
            if shown.kind != Kind::Drag {
                *last = place;
            }
            place
        }
        None => *last,
    };
    let to = if shown.kind == Kind::Drag {
        let end = shown.to.and_then(|(x, y)| normalize(size, x, y));
        *last = end;
        end
    } else {
        None
    };
    (place, to)
}

fn discard(actions: &mut mpsc::Receiver<Shown>) {
    while actions.try_recv().is_ok() {}
}

async fn send_empty(records: &mpsc::Sender<Vec<u8>>, actions: &mut mpsc::Receiver<Shown>) -> bool {
    let record = record::agent(&[]);
    loop {
        tokio::select! {
            biased;
            permit = records.reserve() => match permit {
                Ok(permit) => {
                    permit.send(record);
                    return true;
                }
                Err(_) => return false,
            },
            action = actions.recv() => {
                if action.is_none() {
                    return false;
                }
            }
        }
    }
}

pub(crate) fn spawn(
    hub: Arc<Hub>,
    space: SpaceId,
    connection: Connection,
    actions: mpsc::Receiver<Shown>,
    records: mpsc::Sender<Vec<u8>>,
    registry: Arc<ViewerRegistry>,
) {
    registry.task_started();
    let done = TaskDone(registry);
    tokio::spawn(async move {
        let _done = done;
        run(hub, space, connection, actions, records).await;
    });
}

struct TaskDone(Arc<ViewerRegistry>);

impl Drop for TaskDone {
    fn drop(&mut self) {
        self.0.task_finished();
    }
}

async fn run(
    hub: Arc<Hub>,
    space: SpaceId,
    connection: Connection,
    mut actions: mpsc::Receiver<Shown>,
    records: mpsc::Sender<Vec<u8>>,
) {
    let mut version = hub.version();
    let mut human = hub.human_owns(space);
    let mut last = None;
    let mut seq = 0u64;
    let mut screen = Screen::default();
    loop {
        if actions.is_closed() || records.is_closed() {
            return;
        }
        let owns = hub.human_owns(space);
        if owns && !human {
            human = true;
            last = None;
            discard(&mut actions);
            if !send_empty(&records, &mut actions).await {
                return;
            }
            continue;
        }
        if !owns {
            human = false;
        }
        let trigger = tokio::select! {
            biased;
            changed = hub.changed(version) => Trigger::Changed(changed),
            shown = actions.recv() => Trigger::Action(shown),
            _ = records.closed() => Trigger::Gone,
        };
        match trigger {
            Trigger::Gone | Trigger::Action(None) => return,
            Trigger::Changed(changed) => version = changed,
            Trigger::Action(Some(shown)) => {
                if hub.human_owns(space) {
                    continue;
                }
                let size = screen.get(&connection).await;
                if hub.human_owns(space) {
                    continue;
                }
                let (place, to) = places(&shown, size, &mut last);
                seq = seq.saturating_add(1);
                let at = if shown.sent_at == 0 {
                    now_ms()
                } else {
                    shown.sent_at
                };
                let action = ActionOut::new(seq, at, shown.kind, place, to);
                let record = record::agent(std::slice::from_ref(&action));
                match records.try_send(record) {
                    Ok(()) => {}
                    Err(TrySendError::Full(_)) => {}
                    Err(TrySendError::Closed(_)) => return,
                }
            }
        }
    }
}
