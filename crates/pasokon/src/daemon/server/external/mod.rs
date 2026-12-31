//! The `/x` external viewer page routes: guard, files, calls and WebSocket.

mod call;
mod enter;
mod guard;
mod headers;
mod media;
mod page;
mod upstream;
mod watch;

pub(crate) use call::call;
pub(crate) use enter::enter;
pub(crate) use guard::{GuardState, guard};
pub(crate) use headers::not_found;
pub(crate) use media::connect;
pub(crate) use page::{file, index};
pub(crate) use watch::watch;
