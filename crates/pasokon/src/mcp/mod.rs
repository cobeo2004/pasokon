//! The MCP server over stdin and stdout.

mod answer;
mod child;
mod direct;
mod execute;
mod input;
mod search;
mod serve;
mod server;
mod spawn;
mod tools;
mod wire;

pub use child::run as script_worker;
pub use serve::run;
pub use server::{Mode, Server};
