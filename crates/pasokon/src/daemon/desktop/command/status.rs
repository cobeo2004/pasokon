//! Reading a command's exit status.

use cua_spacesd_client::{ExitStatus, pb};
use pasokon_core::CoreError;

use crate::daemon::desktop::errors;

pub(crate) fn check(status: &ExitStatus) -> Result<(), CoreError> {
    let only_error = status.error.is_some()
        && status.code.is_none()
        && status.signal.is_none()
        && status.signal_number.is_none()
        && !status.timed_out;
    if only_error {
        Err(errors::desktop_failed())
    } else {
        Ok(())
    }
}

pub(crate) fn signal_name(status: &ExitStatus) -> Option<&str> {
    if let Some(name) = status.signal_name.as_deref()
        && !name.is_empty()
    {
        return Some(name);
    }
    match status.signal {
        Some(pb::Signal::Hup) => Some("HUP"),
        Some(pb::Signal::Int) => Some("INT"),
        Some(pb::Signal::Quit) => Some("QUIT"),
        Some(pb::Signal::Kill) => Some("KILL"),
        Some(pb::Signal::Usr1) => Some("USR1"),
        Some(pb::Signal::Usr2) => Some("USR2"),
        Some(pb::Signal::Term) => Some("TERM"),
        Some(pb::Signal::Cont) => Some("CONT"),
        Some(pb::Signal::Stop) => Some("STOP"),
        Some(pb::Signal::Tstp) => Some("TSTP"),
        Some(pb::Signal::Winch) => Some("WINCH"),
        _ => None,
    }
}
