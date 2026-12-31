//! The shared daemon client: daemon lookup, caller identity and tool calls.

mod call;
mod caller;
mod error;
mod http;
mod info;
pub mod takeover;

pub use call::{Answer, DaemonClient};
pub use caller::{Agent, Space, agent, space};
pub use error::ClientError;
pub use info::{DaemonInfo, read as read_info, read_in as read_info_in};
