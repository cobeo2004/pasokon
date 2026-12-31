//! The one live viewer in the daemon: its id, Space, commands and close.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Mutex as StdMutex};
use std::time::Duration;

use pasokon_core::{CoreError, SpaceId};
use tokio::sync::mpsc;
use tokio::sync::mpsc::UnboundedSender;
use tokio_util::sync::CancellationToken;

use super::super::connection::Connection;
use super::super::connections::Connections;
use super::super::errors;
use super::agent::{Shown, now_ms};
use super::media::Media;
use super::profile::{Codec, Profile};
use super::record::EndWhy;
use super::run::Runner;
use super::stills::{self, StillFrame};
use crate::daemon::Hub;

const OPEN_SECONDS: u64 = 8;

/// A command sent to the live viewer task.
pub(crate) enum Command {
    Profile(Profile),
    Key,
}

/// The registered viewer and the channel that reaches its task.
pub(crate) struct LiveViewer {
    id: String,
    space: SpaceId,
    commands: UnboundedSender<Command>,
    replaced: CancellationToken,
    agent: mpsc::Sender<Shown>,
}

impl LiveViewer {
    pub(crate) fn new(
        id: String,
        space: SpaceId,
        commands: UnboundedSender<Command>,
        replaced: CancellationToken,
        agent: mpsc::Sender<Shown>,
    ) -> Self {
        Self {
            id,
            space,
            commands,
            replaced,
            agent,
        }
    }

    pub(crate) fn replace(self) {
        self.replaced.cancel();
    }
}

/// The daemon's single viewer slot and the lock that orders openings.
pub(crate) struct ViewerRegistry {
    current: Mutex<Option<LiveViewer>>,
    opening: tokio::sync::Mutex<()>,
    tasks: AtomicUsize,
}

impl ViewerRegistry {
    pub(crate) fn new() -> Self {
        Self {
            current: Mutex::new(None),
            opening: tokio::sync::Mutex::new(()),
            tasks: AtomicUsize::new(0),
        }
    }

    pub(crate) async fn open_lock(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.opening.lock().await
    }

    /// Installs a new viewer and returns the old one, if any.
    pub(crate) fn install(&self, viewer: LiveViewer) -> Option<LiveViewer> {
        self.lock().replace(viewer)
    }

    /// Removes the viewer only when its id is still the live one.
    pub(crate) fn remove(&self, id: &str) {
        let mut current = self.lock();
        if current.as_ref().is_some_and(|viewer| viewer.id == id) {
            *current = None;
        }
    }

    pub(crate) fn space_of(&self, id: &str) -> Option<SpaceId> {
        let current = self.lock();
        current
            .as_ref()
            .filter(|viewer| viewer.id == id)
            .map(|viewer| viewer.space)
    }

    pub(crate) fn set_profile(&self, id: &str, profile: Profile) -> bool {
        self.send(id, Command::Profile(profile))
    }

    pub(crate) fn request_key(&self, id: &str) -> bool {
        self.send(id, Command::Key)
    }

    /// Shows an agent action to the live viewer when it watches this Space.
    pub(crate) fn show(&self, space: SpaceId, mut shown: Shown) {
        shown.sent_at = now_ms();
        let current = self.lock();
        if let Some(viewer) = current.as_ref().filter(|viewer| viewer.space == space) {
            let _ = viewer.agent.try_send(shown);
        }
    }

    pub(crate) fn task_started(&self) {
        self.tasks.fetch_add(1, Ordering::SeqCst);
    }

    pub(crate) fn task_finished(&self) {
        self.tasks.fetch_sub(1, Ordering::SeqCst);
    }

    #[cfg(feature = "testing")]
    pub(crate) fn agent_tasks(&self) -> usize {
        self.tasks.load(Ordering::SeqCst)
    }

    fn send(&self, id: &str, command: Command) -> bool {
        let current = self.lock();
        match current.as_ref().filter(|viewer| viewer.id == id) {
            Some(viewer) => viewer.commands.send(command).is_ok(),
            None => false,
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<LiveViewer>> {
        match self.current.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}

pub(crate) enum Initial {
    Video(Box<Media>),
    Still(StillFrame, u32),
}

pub(crate) async fn open_initial(
    connection: &Connection,
    profile: Profile,
    codecs: &[Codec],
) -> Result<Initial, CoreError> {
    if profile.uses_video(codecs) {
        let media = Media::open(
            connection.clone(),
            profile,
            profile.max_dimension(),
            profile.bitrate_kbps(),
        )
        .await?;
        Ok(Initial::Video(Box::new(media)))
    } else {
        let mut dimension = profile.max_dimension();
        match stills::capture(connection, &mut dimension).await? {
            Some(frame) => Ok(Initial::Still(frame, dimension)),
            None => Err(errors::desktop_failed()),
        }
    }
}

pub(crate) async fn open_with_limit(
    connections: Arc<Connections>,
    space: SpaceId,
    profile: Profile,
    codecs: &[Codec],
) -> Result<(Connection, Initial), CoreError> {
    match tokio::time::timeout(Duration::from_secs(OPEN_SECONDS), async {
        let connection = connections.acquire(space).await?;
        let initial = open_initial(&connection, profile, codecs).await?;
        Ok((connection, initial))
    })
    .await
    {
        Ok(result) => result,
        Err(_) => Err(errors::timeout_error()),
    }
}

pub(crate) struct Session {
    pub(crate) hub: Arc<Hub>,
    pub(crate) registry: Arc<ViewerRegistry>,
    pub(crate) space: SpaceId,
    pub(crate) viewer_id: String,
    pub(crate) profile: Profile,
    pub(crate) codecs: Vec<Codec>,
    pub(crate) connection: Connection,
    pub(crate) initial: Initial,
    pub(crate) commands: mpsc::UnboundedReceiver<Command>,
    pub(crate) frames: mpsc::Sender<Vec<u8>>,
    pub(crate) reason: Arc<StdMutex<Option<EndWhy>>>,
    pub(crate) caller_gone: CancellationToken,
    pub(crate) shutdown: CancellationToken,
    pub(crate) replaced: CancellationToken,
}

impl Runner {
    pub(super) async fn finish(mut self, why: EndWhy) {
        self.registry.remove(&self.viewer_id);
        self.active = None;
        self.key_wait = None;
        self.retry_at = None;
        self.next_still = None;
        self.pending_still = None;
        crate::daemon::hub::person::release_on_viewer_end(&self.hub, &self.connection).await;
        if let Ok(mut guard) = self.reason.lock() {
            *guard = Some(why);
        }
    }
}

pub(super) async fn wait_deadline(deadline: Option<tokio::time::Instant>) {
    match deadline {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}
