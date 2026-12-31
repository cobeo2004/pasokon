//! Live video, stills and the viewer's task.

mod agent;
mod gate;
mod media;
mod packet;
mod profile;
mod record;
mod registry;
mod run;
mod stills;

pub(crate) use profile::{Codec, Profile};
pub(crate) use record::{EndWhy, ended, opened};
pub(crate) use registry::{LiveViewer, ViewerRegistry};
pub(crate) use registry::{Session, open_with_limit};
pub(crate) use run::spawn;
pub(crate) use agent::{ActionOut, Kind, Shown, spawn as spawn_agent};
