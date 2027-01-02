//! The lock that lets one download run per home.

use std::fs::File as StdFile;
use std::path::Path;

use rustix::fs::FlockOperation;
use rustix::io::Errno;

use super::error::FetchError;
use super::files;

/// Takes the one lock of a download folder; it ends with the returned file.
///
/// Two downloads would write into the same parts, and each one's hash covers only the bytes it got
/// itself, not what the other one left in the file.
pub(crate) fn take(path: &Path) -> Result<StdFile, FetchError> {
    let file = files::open_write(path, true, false, false)?;
    match rustix::fs::flock(&file, FlockOperation::NonBlockingLockExclusive) {
        Ok(()) => Ok(file),
        Err(Errno::WOULDBLOCK) => Err(FetchError::Busy),
        Err(err) => Err(FetchError::from_errno(err)),
    }
}
