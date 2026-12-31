//! Agent mouse and keyboard actions for the viewer's pointer.

mod action;
mod task;

pub(crate) use action::{ActionOut, Kind, Shown, now_ms};
pub(crate) use task::spawn;
