//! Desktop tools over a Space's cua-spacesd connection.

mod connections;
mod driver;
mod errors;
pub(crate) mod input;
pub(crate) mod look;
pub(crate) mod manage;
mod window_id;

pub(crate) use connections::{Call, Connections, SpaceSpec, parse_args, resolve_space};

pub(crate) use errors::invalid_input;
