//! Moving clipboard text between the Mac and a Space for a person.

mod fetch;
mod host;
mod send;

pub(crate) use fetch::fetch;
pub(crate) use host::{HostClipboard, MAX_TEXT_BYTES, too_large};
pub(crate) use send::send;
