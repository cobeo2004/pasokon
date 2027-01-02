//! Opening, creating and linking host files under a workspace folder.

use std::ffi::OsString;
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::OwnedFd;
use std::path::Path;
#[cfg(feature = "testing")]
use std::path::PathBuf;

use pasokon_core::{CoreError, Limits, check_file_size};
use rustix::fs::{
    AtFlags, FileType, Mode, OFlags, fstat, fsync, linkat, mkdirat, open, openat, statat, unlinkat,
};
use rustix::io::Errno;

use super::super::errors;
#[cfg(feature = "testing")]
use super::host_hook;

fn map_err(errno: Errno) -> CoreError {
    match errno {
        Errno::NOSPC | Errno::DQUOT => errors::local_disk_full(),
        _ => errors::local_io(),
    }
}

fn io_err(error: &std::io::Error) -> CoreError {
    match Errno::from_io_error(error) {
        Some(errno) => map_err(errno),
        None => errors::local_io(),
    }
}

fn dir_flags() -> OFlags {
    OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC
}

fn path_err(errno: Errno) -> CoreError {
    match errno {
        Errno::NOENT | Errno::LOOP | Errno::NOTDIR => errors::path_not_allowed(),
        _ => map_err(errno),
    }
}

fn open_root(root: &Path) -> Result<OwnedFd, CoreError> {
    let flags = OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW_ANY;
    open(root, flags, Mode::empty()).map_err(path_err)
}

fn open_required(root: &Path, parts: &[OsString]) -> Result<OwnedFd, CoreError> {
    let mut dir = open_root(root)?;
    for name in parts {
        dir = openat(&dir, name.as_os_str(), dir_flags(), Mode::empty()).map_err(path_err)?;
    }
    Ok(dir)
}

fn open_optional(root: &Path, parts: &[OsString]) -> Result<Option<OwnedFd>, CoreError> {
    let mut dir = open_root(root)?;
    for name in parts {
        match openat(&dir, name.as_os_str(), dir_flags(), Mode::empty()) {
            Ok(next) => dir = next,
            Err(Errno::NOENT) => return Ok(None),
            Err(Errno::LOOP | Errno::NOTDIR) => return Err(errors::path_not_allowed()),
            Err(errno) => return Err(map_err(errno)),
        }
    }
    Ok(Some(dir))
}

#[cfg(feature = "testing")]
fn joined(root: &Path, parts: &[OsString]) -> PathBuf {
    let mut path = root.to_path_buf();
    for part in parts {
        path.push(part);
    }
    path
}

fn split_last(parts: &[OsString]) -> Result<(&OsString, &[OsString]), CoreError> {
    match parts.split_last() {
        Some((last, dirs)) => Ok((last, dirs)),
        None => Err(errors::path_not_allowed()),
    }
}

/// Opens a regular file inside the workspace without following any link.
pub(crate) fn open_file(root: &Path, parts: &[OsString]) -> Result<(File, u64, bool), CoreError> {
    let (last, dirs) = split_last(parts)?;
    let dir = open_required(root, dirs)?;
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let fd = openat(&dir, last.as_os_str(), flags, Mode::empty()).map_err(|errno| match errno {
        Errno::NOENT => errors::file_not_found(),
        Errno::LOOP | Errno::NOTDIR => errors::path_not_allowed(),
        _ => map_err(errno),
    })?;
    let stat = fstat(&fd).map_err(map_err)?;
    if !FileType::from_raw_mode(stat.st_mode).is_file() {
        return Err(errors::path_not_allowed());
    }
    let size = match u64::try_from(stat.st_size) {
        Ok(size) => size,
        Err(_) => return Err(errors::local_io()),
    };
    let exec = stat.st_mode & 0o100 != 0;
    Ok((File::from(fd), size, exec))
}

/// Reads a regular file inside the workspace, at most the limit plus one byte.
pub(crate) fn read_file(
    root: &Path,
    parts: &[OsString],
    limits: Limits,
) -> Result<Vec<u8>, CoreError> {
    let (_last, _dirs) = split_last(parts)?;
    #[cfg(feature = "testing")]
    host_hook::on_read(&joined(root, parts));
    let (file, size, _exec) = open_file(root, parts)?;
    check_file_size(size, &limits)?;
    let cap = limits.max_file_bytes.saturating_add(1);
    let mut bytes = Vec::new();
    file.take(cap)
        .read_to_end(&mut bytes)
        .map_err(|error| io_err(&error))?;
    check_file_size(bytes.len() as u64, &limits)?;
    Ok(bytes)
}

/// Checks that the final name is free to create, without following links.
pub(crate) fn check_free(root: &Path, parts: &[OsString]) -> Result<(), CoreError> {
    let (last, dirs) = split_last(parts)?;
    let Some(dir) = open_optional(root, dirs)? else {
        return Ok(());
    };
    match statat(&dir, last.as_os_str(), AtFlags::SYMLINK_NOFOLLOW) {
        Err(Errno::NOENT) => Ok(()),
        Err(Errno::LOOP | Errno::NOTDIR) => Err(errors::path_not_allowed()),
        Err(errno) => Err(map_err(errno)),
        Ok(stat) => {
            let kind = FileType::from_raw_mode(stat.st_mode);
            if kind.is_symlink() {
                Err(errors::path_not_allowed())
            } else if kind.is_dir() {
                Err(errors::invalid_input())
            } else {
                Err(errors::already_there())
            }
        }
    }
}

struct TempGuard<'a> {
    dir: &'a OwnedFd,
    name: OsString,
}

impl Drop for TempGuard<'_> {
    fn drop(&mut self) {
        let _ = unlinkat(self.dir, self.name.as_os_str(), AtFlags::empty());
    }
}

/// Creates a new file by linking a fully written temporary file into place.
pub(crate) fn write_new(root: &Path, parts: &[OsString], bytes: &[u8]) -> Result<u64, CoreError> {
    let (last, dirs) = split_last(parts)?;
    let mut dir = open_root(root)?;
    for name in dirs {
        dir = match openat(&dir, name.as_os_str(), dir_flags(), Mode::empty()) {
            Ok(fd) => fd,
            Err(Errno::NOENT) => {
                match mkdirat(&dir, name.as_os_str(), Mode::from(0o755)) {
                    Ok(()) | Err(Errno::EXIST) => {}
                    Err(errno) => return Err(map_err(errno)),
                }
                openat(&dir, name.as_os_str(), dir_flags(), Mode::empty()).map_err(path_err)?
            }
            Err(Errno::LOOP | Errno::NOTDIR) => return Err(errors::path_not_allowed()),
            Err(errno) => return Err(map_err(errno)),
        };
    }
    let random = getrandom::u64().unwrap_or_default();
    let temp = OsString::from(format!(".pasokon-{random:016x}.part"));
    let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let fd = openat(&dir, temp.as_os_str(), flags, Mode::from(0o600)).map_err(map_err)?;
    let _guard = TempGuard {
        dir: &dir,
        name: temp.clone(),
    };
    let mut file = File::from(fd);
    file.write_all(bytes).map_err(|error| io_err(&error))?;
    fsync(&file).map_err(map_err)?;
    drop(file);
    #[cfg(feature = "testing")]
    host_hook::on_write(&joined(root, parts));
    #[cfg(feature = "testing")]
    let link = if host_hook::take_link_notsup(&joined(root, parts)) {
        Err(Errno::NOTSUP)
    } else {
        linkat(
            &dir,
            temp.as_os_str(),
            &dir,
            last.as_os_str(),
            AtFlags::empty(),
        )
    };
    #[cfg(not(feature = "testing"))]
    let link = linkat(
        &dir,
        temp.as_os_str(),
        &dir,
        last.as_os_str(),
        AtFlags::empty(),
    );
    match link {
        Ok(()) => Ok(bytes.len() as u64),
        Err(Errno::EXIST) => Err(errors::already_there()),
        Err(errno) if errno == Errno::NOTSUP || errno == Errno::OPNOTSUPP => {
            copy_new(&dir, last, bytes)
        }
        Err(errno) => Err(map_err(errno)),
    }
}

/// For a volume without hard links: creates the final name itself, never replacing a file.
fn copy_new(dir: &OwnedFd, name: &OsString, bytes: &[u8]) -> Result<u64, CoreError> {
    let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let fd =
        openat(dir, name.as_os_str(), flags, Mode::from(0o600)).map_err(|errno| match errno {
            Errno::EXIST => errors::already_there(),
            _ => map_err(errno),
        })?;
    let mut file = File::from(fd);
    let written = file
        .write_all(bytes)
        .map_err(|error| io_err(&error))
        .and_then(|()| fsync(&file).map_err(map_err));
    if let Err(error) = written {
        let _ = unlinkat(dir, name.as_os_str(), AtFlags::empty());
        return Err(error);
    }
    Ok(bytes.len() as u64)
}

/// Reads a link's target inside the workspace without following any other link.
pub(crate) fn read_link(root: &Path, parts: &[OsString]) -> Result<OsString, CoreError> {
    let (last, dirs) = split_last(parts)?;
    let dir = open_required(root, dirs)?;
    match rustix::fs::readlinkat(&dir, last.as_os_str(), Vec::new()) {
        Ok(target) => Ok(std::os::unix::ffi::OsStringExt::from_vec(
            target.into_bytes(),
        )),
        Err(Errno::INVAL) => Err(errors::path_not_allowed()),
        Err(errno) => Err(path_err(errno)),
    }
}
