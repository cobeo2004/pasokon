//! Desktop tools over a Space's cua-spacesd connection.

mod abort;
pub(crate) mod browser;
mod call;
pub(crate) mod clipboard;
pub(crate) mod command;
pub(crate) mod connection;
mod connections;
mod driver;
mod errors;
pub(crate) mod files;
pub(crate) mod input;
pub(crate) mod look;
pub(crate) mod manage;
pub(crate) mod person;
pub(crate) mod project;
pub(crate) mod viewer;
mod window_id;

pub(crate) use call::Call;
pub(crate) use connections::{Connections, Timeouts};

pub(crate) use errors::{caller_gone_error, invalid_input};
