//! What an external viewer page is: its nonces, sessions, pinned files and closing.

mod close;
mod nonces;
mod open_media;
mod page;
mod registry;
mod session;
mod watch;

pub(crate) use close::{close_media_at_once, spawn_close_left_media, spawn_close_media};
pub(crate) use nonces::NONCE_TTL_MS;
pub(crate) use open_media::{OpenMediaRead, read_open_media, request_media_id};
pub(crate) use page::{PageError, page_spec};
pub(crate) use registry::ExternalViewers;
pub(crate) use session::{Session, SocketGuard};
pub(crate) use watch::spawn_watch;
