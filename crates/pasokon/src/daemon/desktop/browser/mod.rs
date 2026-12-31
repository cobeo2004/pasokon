//! Browser tools that drive our own Chromium through its loopback control port.

mod click;
mod eval;
mod helper;
mod open;
mod state;
mod type_text;

pub(crate) use click::{ClickArgs, browser_click};
pub(crate) use eval::{EvalArgs, browser_eval};
pub(crate) use open::{OpenArgs, browser_open};
pub(crate) use state::{StateArgs, browser_state};
pub(crate) use type_text::{TypeArgs, browser_type};
