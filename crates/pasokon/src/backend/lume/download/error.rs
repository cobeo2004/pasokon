//! The fixed errors of the macOS image download.

use std::fmt;

/// Why the macOS image or gateway download stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FetchError {
    /// Not enough free space for what is still missing, the unpack and the margin.
    NoRoom {
        /// Bytes the download needs, including the unpack and the margin.
        needed: u64,
        /// Bytes the filesystem can still take.
        free: u64,
    },
    /// No byte came for the stall limit, or the client refused an address or redirect.
    Unreachable,
    /// The registry answered 404 or 410.
    Gone,
    /// The bytes did not match their pinned hash, or the manifest was not valid.
    Corrupt,
    /// The caller cancelled or dropped the download.
    Cancelled,
    /// Another download into the same home is running.
    Busy,
    /// A link, folder or other thing is in the way of one of our paths.
    Blocked,
    /// A local file operation failed.
    Io,
}

impl fmt::Display for FetchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sentence = match self {
            Self::NoRoom { .. } => "There is not enough free disk space.",
            Self::Unreachable => "The download could not reach its source.",
            Self::Gone => "The download is no longer available.",
            Self::Corrupt => "The downloaded data is not valid.",
            Self::Cancelled => "The download was cancelled.",
            Self::Busy => "The download is already running.",
            Self::Blocked => "A file or folder is in the way of the download.",
            Self::Io => "The download could not be saved.",
        };
        f.write_str(sentence)
    }
}

impl std::error::Error for FetchError {}

impl FetchError {
    pub(crate) fn from_errno(err: rustix::io::Errno) -> Self {
        use rustix::io::Errno;
        match err {
            Errno::NOSPC | Errno::DQUOT => Self::NoRoom { needed: 0, free: 0 },
            Errno::LOOP | Errno::NOTDIR | Errno::ISDIR => Self::Blocked,
            _ => Self::Io,
        }
    }

    pub(crate) fn from_io(err: &std::io::Error) -> Self {
        match err.raw_os_error() {
            Some(code)
                if code == rustix::io::Errno::NOSPC.raw_os_error()
                    || code == rustix::io::Errno::DQUOT.raw_os_error() =>
            {
                Self::NoRoom { needed: 0, free: 0 }
            }
            _ => Self::Io,
        }
    }
}

/// A request error that may be retried or ends the download.
#[derive(Debug)]
pub(crate) enum AttemptError {
    Retry,
    Fatal(FetchError),
}

impl From<FetchError> for AttemptError {
    fn from(error: FetchError) -> Self {
        Self::Fatal(error)
    }
}

#[cfg(test)]
mod tests {
    use super::FetchError;

    #[test]
    fn a_full_disk_is_no_room() {
        let err = std::io::Error::from_raw_os_error(rustix::io::Errno::NOSPC.raw_os_error());
        assert!(matches!(
            FetchError::from_io(&err),
            FetchError::NoRoom { .. }
        ));
    }

    #[test]
    fn messages_are_one_plain_sentence() {
        let errors = [
            FetchError::NoRoom {
                needed: 12,
                free: 3,
            },
            FetchError::Unreachable,
            FetchError::Gone,
            FetchError::Corrupt,
            FetchError::Cancelled,
            FetchError::Busy,
            FetchError::Blocked,
            FetchError::Io,
        ];
        for error in errors {
            let text = error.to_string();
            assert!(text.ends_with('.'));
            assert!(!text.contains('/'));
        }
    }
}
