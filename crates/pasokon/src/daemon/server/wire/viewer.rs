//! Viewer route request bodies.

use serde::Deserialize;

use crate::daemon::desktop::viewer::{Codec, Profile};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct OpenBody {
    pub(crate) profile: Profile,
    pub(crate) codecs: Vec<Codec>,
}

impl OpenBody {
    pub(crate) fn valid_codecs(&self) -> bool {
        if self.codecs.is_empty() || self.codecs.len() > 2 {
            return false;
        }
        !(self.codecs.len() == 2 && self.codecs[0] == self.codecs[1])
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProfileBody {
    pub(crate) profile: Profile,
}
