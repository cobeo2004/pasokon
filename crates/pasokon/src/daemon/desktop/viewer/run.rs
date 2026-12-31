//! The viewer task: source, gate, commands, failures and the end reason.

use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use pasokon_core::SpaceId;
use tokio::sync::mpsc;
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::Message;
use tokio_util::sync::CancellationToken;

use super::super::connection::Connection;
use super::gate::Gate;
use super::media::{self, Media};
use super::profile::{Codec, Profile};
use super::record::EndWhy;
use super::registry::{Command, Session, ViewerRegistry, wait_deadline};
use super::stills::{self, StillFrame};
use crate::daemon::Hub;
use crate::daemon::hub::ViewerSpace;

pub(super) const KEY_WAIT: Duration = Duration::from_secs(2);
const FAILURE_WINDOW: Duration = Duration::from_secs(10);

pub(super) enum Active {
    Video(Box<Media>),
    Stills,
}

enum Trigger {
    Command(Option<Command>),
    Video(Option<Result<Message, tokio_tungstenite::tungstenite::Error>>),
    Timer,
}

pub(super) struct Runner {
    pub(super) hub: Arc<Hub>,
    pub(super) registry: Arc<ViewerRegistry>,
    pub(super) space: SpaceId,
    pub(super) viewer_id: String,
    pub(super) connection: Connection,
    pub(super) profile: Profile,
    pub(super) codecs: Vec<Codec>,
    pub(super) commands: mpsc::UnboundedReceiver<Command>,
    pub(super) frames: mpsc::Sender<Vec<u8>>,
    pub(super) reason: Arc<StdMutex<Option<EndWhy>>>,
    pub(super) caller_gone: CancellationToken,
    pub(super) shutdown: CancellationToken,
    pub(super) replaced: CancellationToken,
    pub(super) active: Option<Active>,
    pub(super) gate: Gate,
    pub(super) key_wait: Option<Instant>,
    pub(super) retry_at: Option<Instant>,
    pub(super) next_still: Option<Instant>,
    pub(super) pending_still: Option<StillFrame>,
    pub(super) last_still: Option<(Vec<u8>, Instant)>,
    pub(super) last_still_size: Option<(u32, u32)>,
    failures: Vec<Instant>,
}

pub(crate) fn spawn(session: Session) {
    let runner = Runner::new(session);
    tokio::spawn(async move { runner.run().await });
}

impl Runner {
    fn new(session: Session) -> Self {
        let mut gate = Gate::new(session.profile);
        let (active, pending_still) = match session.initial {
            super::registry::Initial::Video(media) => {
                gate.new_session();
                (Some(Active::Video(media)), None)
            }
            super::registry::Initial::Still(frame, dimension) => {
                gate.set_max_dimension(dimension);
                gate.new_session();
                (Some(Active::Stills), Some(frame))
            }
        };
        Self {
            hub: session.hub,
            registry: session.registry,
            space: session.space,
            viewer_id: session.viewer_id,
            connection: session.connection,
            profile: session.profile,
            codecs: session.codecs,
            commands: session.commands,
            frames: session.frames,
            reason: session.reason,
            caller_gone: session.caller_gone,
            shutdown: session.shutdown,
            replaced: session.replaced,
            active,
            gate,
            key_wait: None,
            retry_at: None,
            next_still: None,
            pending_still,
            last_still: None,
            last_still_size: None,
            failures: Vec::new(),
        }
    }

    async fn run(mut self) {
        let hub = Arc::clone(&self.hub);
        let space = self.space;
        let caller_gone = self.caller_gone.clone();
        let shutdown = self.shutdown.clone();
        let replaced = self.replaced.clone();
        let why = tokio::select! {
            biased;
            why = wait_for_end(hub, space, caller_gone, shutdown, replaced) => why,
            why = self.work() => why,
        };
        self.finish(why).await;
    }

    async fn work(&mut self) -> EndWhy {
        loop {
            self.flush_pending().await;
            let video = matches!(self.active, Some(Active::Video(_)));
            let deadline = self.next_deadline();
            let commands = &mut self.commands;
            let trigger = tokio::select! {
                command = commands.recv() => Trigger::Command(command),
                message = media::next_video(&mut self.active), if video => Trigger::Video(message),
                _ = wait_deadline(deadline) => Trigger::Timer,
            };
            if let Some(why) = self.handle(trigger).await {
                return why;
            }
        }
    }

    async fn handle(&mut self, trigger: Trigger) -> Option<EndWhy> {
        match trigger {
            Trigger::Command(None) => Some(EndWhy::Closing),
            Trigger::Command(Some(Command::Profile(profile))) => self.change_profile(profile).await,
            Trigger::Command(Some(Command::Key)) => self.request_key().await,
            Trigger::Video(message) => self.video(message).await,
            Trigger::Timer => self.timer().await,
        }
    }

    pub(super) async fn reopen(&mut self) -> Option<EndWhy> {
        self.active = None;
        self.key_wait = None;
        self.next_still = None;
        self.pending_still = None;
        if self.uses_video() {
            match Media::open(
                self.connection.clone(),
                self.profile,
                self.gate.max_dimension(),
                self.gate.bitrate_kbps(),
            )
            .await
            {
                Ok(media) => {
                    self.active = Some(Active::Video(Box::new(media)));
                    self.gate.new_session();
                    self.last_still_size = None;
                    None
                }
                Err(_) => self.fail_source().await,
            }
        } else {
            let mut dimension = self.gate.max_dimension();
            let captured = stills::capture(&self.connection, &mut dimension).await;
            self.gate.set_max_dimension(dimension);
            match captured {
                Ok(frame) => {
                    self.active = Some(Active::Stills);
                    self.gate.new_session();
                    self.last_still_size = None;
                    if frame.is_none() {
                        self.schedule_still();
                    }
                    self.pending_still = frame;
                    None
                }
                Err(_) => self.fail_source().await,
            }
        }
    }

    pub(super) async fn fail_source(&mut self) -> Option<EndWhy> {
        self.active = None;
        self.key_wait = None;
        self.next_still = None;
        self.pending_still = None;
        let now = Instant::now();
        self.failures
            .retain(|at| now.saturating_duration_since(*at) < FAILURE_WINDOW);
        self.failures.push(now);
        if self.failures.len() >= 4 {
            return Some(EndWhy::StreamFailed);
        }
        let delay = match self.failures.len() {
            1 => Duration::ZERO,
            2 => Duration::from_millis(500),
            _ => Duration::from_secs(1),
        };
        self.retry_at = Some(now + delay);
        None
    }

    async fn timer(&mut self) -> Option<EndWhy> {
        let now = Instant::now();
        if let Some(at) = self.retry_at
            && at <= now
        {
            self.retry_at = None;
            return self.reopen().await;
        }
        if let Some(at) = self.key_wait
            && at <= now
        {
            self.key_wait = None;
            return self.reopen().await;
        }
        self.still_timer(now).await
    }
}

async fn wait_for_end(
    hub: Arc<Hub>,
    space: SpaceId,
    caller_gone: CancellationToken,
    shutdown: CancellationToken,
    replaced: CancellationToken,
) -> EndWhy {
    let mut version = hub.version();
    loop {
        match hub.viewer_space_status(space) {
            ViewerSpace::Running => {}
            ViewerSpace::Stopped => return EndWhy::SpaceStopped,
            ViewerSpace::Closing => return EndWhy::Closing,
        }
        tokio::select! {
            biased;
            _ = caller_gone.cancelled() => return EndWhy::Closing,
            _ = shutdown.cancelled() => return EndWhy::Closing,
            _ = replaced.cancelled() => return EndWhy::Replaced,
            changed = hub.changed(version) => version = changed,
        }
    }
}
