//! No-follow file and folder operations for the download.

use std::fs::File as StdFile;
use std::path::{Component, Path};

use rustix::fs::{FileType, Mode, OFlags, Stat};
use rustix::io::Errno;

use super::error::FetchError;

/// What exists at one of our paths.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Entry {
    Missing,
    File(u64),
    Dir,
}

pub(crate) fn mode_private() -> Mode {
    Mode::RUSR | Mode::WUSR
}

pub(crate) fn mode_executable() -> Mode {
    Mode::RWXU | Mode::RGRP | Mode::XGRP | Mode::ROTH | Mode::XOTH
}

pub(crate) fn inspect(path: &Path) -> Result<Entry, FetchError> {
    match rustix::fs::lstat(path) {
        Ok(stat) => classify(stat),
        Err(Errno::NOENT) => Ok(Entry::Missing),
        Err(err) => Err(open_err(err)),
    }
}

fn classify(stat: Stat) -> Result<Entry, FetchError> {
    match FileType::from_raw_mode(stat.st_mode) {
        FileType::RegularFile => {
            let size = if stat.st_size < 0 {
                0
            } else {
                stat.st_size as u64
            };
            Ok(Entry::File(size))
        }
        FileType::Directory => Ok(Entry::Dir),
        _ => Err(FetchError::Blocked),
    }
}

fn open_err(err: Errno) -> FetchError {
    match err {
        Errno::LOOP | Errno::NOTDIR | Errno::ISDIR => FetchError::Blocked,
        other => FetchError::from_errno(other),
    }
}

fn open_dir_fd(path: &Path) -> Result<rustix::fd::OwnedFd, FetchError> {
    rustix::fs::open(
        path,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(open_err)
}

/// Makes `path` an existing folder of ours, mode 0700, without following links.
pub(crate) fn ensure_dir(path: &Path) -> Result<(), FetchError> {
    match inspect(path)? {
        Entry::Dir => {}
        Entry::Missing => match rustix::fs::mkdir(path, Mode::RWXU) {
            Ok(()) => {}
            Err(Errno::EXIST) => match inspect(path)? {
                Entry::Dir => {}
                _ => return Err(FetchError::Blocked),
            },
            Err(err) => return Err(open_err(err)),
        },
        Entry::File(_) => return Err(FetchError::Blocked),
    }
    let fd = open_dir_fd(path)?;
    rustix::fs::fchmod(&fd, Mode::RWXU).map_err(FetchError::from_errno)?;
    rustix::fs::fsync(&fd).map_err(FetchError::from_errno)?;
    Ok(())
}

/// Ensures `home` and each relative folder below it, mode 0700.
pub(crate) fn ensure_dir_under(home: &Path, relative: &Path) -> Result<(), FetchError> {
    ensure_dir(home)?;
    let mut path = home.to_path_buf();
    for component in relative.components() {
        match component {
            Component::Normal(part) => {
                path.push(part);
                ensure_dir(&path)?;
            }
            _ => return Err(FetchError::Blocked),
        }
    }
    Ok(())
}

/// Checks that `home` and each relative folder exist and are folders; false when missing.
pub(crate) fn dir_chain(home: &Path, relative: &Path) -> Result<bool, FetchError> {
    match inspect(home)? {
        Entry::Dir => {}
        Entry::Missing => return Ok(false),
        Entry::File(_) => return Err(FetchError::Blocked),
    }
    let mut path = home.to_path_buf();
    for component in relative.components() {
        match component {
            Component::Normal(part) => {
                path.push(part);
                match inspect(&path)? {
                    Entry::Dir => {}
                    Entry::Missing => return Ok(false),
                    Entry::File(_) => return Err(FetchError::Blocked),
                }
            }
            _ => return Err(FetchError::Blocked),
        }
    }
    Ok(true)
}

pub(crate) fn sync_dir(path: &Path) -> Result<(), FetchError> {
    let fd = open_dir_fd(path)?;
    rustix::fs::fsync(&fd).map_err(FetchError::from_errno)
}

pub(crate) fn open_read(path: &Path) -> Result<Option<StdFile>, FetchError> {
    match inspect(path)? {
        Entry::Missing => Ok(None),
        Entry::File(_) => {
            let fd = rustix::fs::open(
                path,
                OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(open_err)?;
            Ok(Some(StdFile::from(fd)))
        }
        Entry::Dir => Err(FetchError::Blocked),
    }
}

pub(crate) fn open_write(
    path: &Path,
    create: bool,
    truncate: bool,
    append: bool,
) -> Result<StdFile, FetchError> {
    match inspect(path)? {
        Entry::File(_) => {}
        Entry::Missing if create => {}
        Entry::Dir | Entry::Missing => return Err(FetchError::Io),
    }
    let mut flags = OFlags::WRONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    if create {
        flags |= OFlags::CREATE;
    }
    if append {
        flags |= OFlags::APPEND;
    }
    let fd = rustix::fs::open(path, flags, mode_private()).map_err(open_err)?;
    // Before anything is changed: a second name would be somebody else's file.
    let stat = rustix::fs::fstat(&fd).map_err(FetchError::from_errno)?;
    if !matches!(classify(stat)?, Entry::File(_)) || stat.st_nlink > 1 {
        return Err(FetchError::Blocked);
    }
    rustix::fs::fchmod(&fd, mode_private()).map_err(FetchError::from_errno)?;
    if truncate {
        rustix::fs::ftruncate(&fd, 0).map_err(FetchError::from_errno)?;
    }
    Ok(StdFile::from(fd))
}

/// Sets the mode of a file that is there already.
pub(crate) fn set_mode(path: &Path, mode: Mode) -> Result<(), FetchError> {
    match open_read(path)? {
        Some(file) => rustix::fs::fchmod(&file, mode).map_err(FetchError::from_errno),
        None => Err(FetchError::Io),
    }
}

pub(crate) fn open_append(path: &Path) -> Result<StdFile, FetchError> {
    open_write(path, false, false, true)
}

pub(crate) fn open_create(path: &Path) -> Result<StdFile, FetchError> {
    open_write(path, true, true, false)
}

pub(crate) async fn sync_regular(path: &Path) -> Result<(), FetchError> {
    let std = open_write(path, false, false, false)?;
    let file = tokio::fs::File::from_std(std);
    file.sync_all()
        .await
        .map_err(|err| FetchError::from_io(&err))
}

pub(crate) async fn remove_regular(path: &Path) -> Result<bool, FetchError> {
    match inspect(path)? {
        Entry::Missing => Ok(false),
        Entry::File(_) => {
            rustix::fs::unlink(path).map_err(FetchError::from_errno)?;
            Ok(true)
        }
        Entry::Dir => Err(FetchError::Blocked),
    }
}

pub(crate) fn read_dir_names(path: &Path) -> Result<Vec<String>, FetchError> {
    let fd = open_dir_fd(path)?;
    let mut dir = rustix::fs::Dir::read_from(&fd).map_err(FetchError::from_errno)?;
    let mut names = Vec::new();
    loop {
        match dir.read() {
            Some(Ok(entry)) => {
                let name = entry.file_name();
                if name.to_bytes() == b"." || name.to_bytes() == b".." {
                    continue;
                }
                if let Ok(text) = std::str::from_utf8(name.to_bytes()) {
                    names.push(text.to_owned());
                }
            }
            Some(Err(err)) => return Err(FetchError::from_errno(err)),
            None => break,
        }
    }
    Ok(names)
}

pub(crate) fn rename_replace(old: &Path, new: &Path) -> Result<(), FetchError> {
    match inspect(new)? {
        Entry::Dir => return Err(FetchError::Blocked),
        Entry::File(_) | Entry::Missing => {}
    }
    rustix::fs::rename(old, new).map_err(FetchError::from_errno)?;
    match new.parent() {
        Some(dir) => sync_dir(dir),
        None => Ok(()),
    }
}
