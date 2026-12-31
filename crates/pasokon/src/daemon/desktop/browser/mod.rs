//! Browser tools that drive our own Chromium through its loopback control port.

mod click;
mod eval;
mod helper;
mod open;
mod state;
mod type_text;

pub(crate) use click::browser_click;
pub(crate) use eval::browser_eval;
pub(crate) use open::browser_open;
pub(crate) use state::browser_state;
pub(crate) use type_text::browser_type;
