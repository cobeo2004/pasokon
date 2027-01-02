//! `pasokon doctor`: what is missing before a computer can run.

mod checks;
mod docker;
mod path;
mod print;
mod scripts;
mod service;

pub use checks::{Check, Report, Status};
pub use print::run;
