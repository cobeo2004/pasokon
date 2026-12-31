//! The MCP server over stdin and stdout.

mod answer;
mod direct;
mod execute;
mod input;
mod search;
mod serve;
mod server;
mod tools;

pub use serve::run;
pub use server::{Mode, Server};
