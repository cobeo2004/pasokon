//! The `pasokon` command line: arguments, requests, output and waiting.

mod args;
mod input;
mod output;
mod request;
mod run;
mod takeover;
mod tools;

#[cfg(feature = "testing")]
pub use request::exec_limit;
pub(crate) use run::print_clap_error;
pub use run::run;
