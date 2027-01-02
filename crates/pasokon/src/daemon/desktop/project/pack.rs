//! Compressing the needed files into zlib stream parts.

use std::fs::File;
use std::io::{Read, Write};
use std::path::PathBuf;

use flate2::Compression;
use flate2::write::ZlibEncoder;
use pasokon_core::{CoreError, ErrorCode};
use sha2::{Digest, Sha256};

use super::errors::{self, StepError};
use super::listing::{ListedFile, hex_digest, path_parts};
use crate::daemon::desktop::files::host_dir;

/// The largest part uploaded to the computer.
pub(crate) const PART_BYTES: usize = 8 * 1024 * 1024;
const BLOCK: usize = 64 * 1024;

#[derive(Clone)]
struct PackFile {
    path: String,
    size: u64,
    sha256: String,
    exec: bool,
}

struct Current {
    file: File,
    hasher: Sha256,
    read: u64,
    size: u64,
    sha256: String,
}

/// Produces the compressed stream one part at a time in list order.
pub(crate) struct Packer {
    root: PathBuf,
    files: Vec<PackFile>,
    next_file: usize,
    current: Option<Current>,
    encoder: Option<ZlibEncoder<Vec<u8>>>,
    buffer: Vec<u8>,
    finished: bool,
}

impl Packer {
    /// Collects the needed files from a listing, in list order.
    pub(crate) fn new(
        root: PathBuf,
        files: &[ListedFile],
        need: &[usize],
    ) -> Result<Self, CoreError> {
        let mut picked = Vec::with_capacity(need.len());
        for index in need {
            let file = files.get(*index).ok_or_else(errors::desktop_failed)?;
            picked.push(PackFile {
                path: file.path.clone(),
                size: file.size,
                sha256: file.sha256.clone(),
                exec: file.exec,
            });
        }
        Ok(Self {
            root,
            files: picked,
            next_file: 0,
            current: None,
            encoder: Some(ZlibEncoder::new(Vec::new(), Compression::new(1))),
            buffer: Vec::new(),
            finished: false,
        })
    }

    /// Returns how many files were fully packed so far.
    pub(crate) fn files_done(&self) -> usize {
        self.next_file
    }

    /// Makes the next part, or `None` once the whole stream is made.
    pub(crate) fn next_part(&mut self) -> Result<Option<Vec<u8>>, StepError> {
        loop {
            if self.buffer.len() >= PART_BYTES {
                let rest = self.buffer.split_off(PART_BYTES);
                return Ok(Some(std::mem::replace(&mut self.buffer, rest)));
            }
            if self.finished {
                if self.buffer.is_empty() {
                    return Ok(None);
                }
                return Ok(Some(std::mem::take(&mut self.buffer)));
            }
            if self.current.is_none() {
                if self.next_file < self.files.len() {
                    self.open_current()?;
                    continue;
                }
                self.finish_stream()?;
                continue;
            }
            self.read_block()?;
        }
    }

    fn open_current(&mut self) -> Result<(), StepError> {
        let Some(pack) = self.files.get(self.next_file) else {
            return Err(StepError::Failed(errors::local_io()));
        };
        let parts = path_parts(&pack.path).map_err(StepError::Failed)?;
        let (file, size, exec) = match host_dir::open_file(&self.root, &parts) {
            Ok(value) => value,
            Err(error)
                if matches!(
                    error.code,
                    ErrorCode::PathNotAllowed | ErrorCode::InvalidInput
                ) =>
            {
                return Err(StepError::Changed);
            }
            Err(error) => return Err(StepError::Failed(error)),
        };
        if size != pack.size || exec != pack.exec {
            return Err(StepError::Changed);
        }
        self.current = Some(Current {
            file,
            hasher: Sha256::new(),
            read: 0,
            size: pack.size,
            sha256: pack.sha256.clone(),
        });
        Ok(())
    }

    fn read_block(&mut self) -> Result<(), StepError> {
        let mut buf = [0u8; BLOCK];
        let count = {
            let Some(current) = self.current.as_mut() else {
                return Err(StepError::Failed(errors::local_io()));
            };
            current
                .file
                .read(&mut buf)
                .map_err(|_| StepError::Failed(errors::local_io()))?
        };
        if count == 0 {
            let Some(current) = self.current.take() else {
                return Err(StepError::Failed(errors::local_io()));
            };
            let digest = hex_digest(&current.hasher.finalize());
            if current.read != current.size || digest != current.sha256 {
                return Err(StepError::Changed);
            }
            self.next_file += 1;
            return Ok(());
        }
        let Some(current) = self.current.as_mut() else {
            return Err(StepError::Failed(errors::local_io()));
        };
        current.read = current.read.saturating_add(count as u64);
        if current.read > current.size {
            return Err(StepError::Changed);
        }
        current.hasher.update(&buf[..count]);
        let Some(encoder) = self.encoder.as_mut() else {
            return Err(StepError::Failed(errors::local_io()));
        };
        encoder
            .write_all(&buf[..count])
            .map_err(|_| StepError::Failed(errors::local_io()))?;
        let made = std::mem::take(encoder.get_mut());
        self.buffer.extend_from_slice(&made);
        Ok(())
    }

    fn finish_stream(&mut self) -> Result<(), StepError> {
        let Some(encoder) = self.encoder.take() else {
            return Err(StepError::Failed(errors::local_io()));
        };
        let tail = encoder
            .finish()
            .map_err(|_| StepError::Failed(errors::local_io()))?;
        self.buffer.extend_from_slice(&tail);
        self.finished = true;
        Ok(())
    }
}
