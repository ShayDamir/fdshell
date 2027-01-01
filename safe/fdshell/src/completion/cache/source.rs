//! The `DirSource` seam: what a scan reads through, so the cache can be
//! pinned in-process with a scripted fake. The real adapter reads a
//! `LocalFd` through a clone, so the caller's fd offset never moves.

use alloc::vec::Vec;

use sys::fcntl::SEEK_SET;
use sys::stat::FileStat;
use sys::{LocalFd, SyscallError};

use super::ListingEntry;

/// One pinned directory, as a scan sees it: stat for the key, then a
/// reader lifecycle over batches. Infallible at the `lookup` level — an
/// error here degrades, it never propagates.
pub(crate) trait DirSource {
    fn fd(&self) -> i32;
    fn stat(&mut self) -> Result<FileStat, SyscallError>;
    fn open_reader(&mut self) -> Result<(), SyscallError>;
    fn next_batch(&mut self) -> Result<Option<Vec<ListingEntry>>, SyscallError>;
    fn close_reader(&mut self);
}

/// The real adapter over a pinned `LocalFd`. `open_reader` clones the fd
/// (`F_DUPFD_CLOEXEC` via `try_clone`) and rewinds the clone — a dup shares
/// the offset, so without the `lseek` a scanned fd would read at EOF;
/// batches read from the clone and `close_reader` drops it.
pub(crate) struct LocalFdSource<'a> {
    fd: &'a LocalFd,
    reader: Option<LocalFd>,
}

impl<'a> LocalFdSource<'a> {
    pub(crate) fn new(fd: &'a LocalFd) -> Self {
        Self { fd, reader: None }
    }
}

impl DirSource for LocalFdSource<'_> {
    fn fd(&self) -> i32 {
        self.fd.as_raw()
    }

    fn stat(&mut self) -> Result<FileStat, SyscallError> {
        self.fd.fstat()
    }

    fn open_reader(&mut self) -> Result<(), SyscallError> {
        let clone = self.fd.try_clone()?;
        // A dup shares the file offset, so rewind the clone before reading;
        // the caller's fd keeps whatever offset it had.
        clone.lseek(0, SEEK_SET)?;
        self.reader = Some(clone);
        Ok(())
    }

    fn next_batch(&mut self) -> Result<Option<Vec<ListingEntry>>, SyscallError> {
        let Some(reader) = self.reader.as_ref() else {
            return Ok(None);
        };
        let Some(batch) = reader.dir_batch()? else {
            return Ok(None);
        };
        Ok(Some(
            batch
                .iter()
                .map(|entry| ListingEntry {
                    name: entry.name.to_vec(),
                    d_type: entry.d_type,
                })
                .collect(),
        ))
    }

    fn close_reader(&mut self) {
        self.reader = None;
    }
}

#[cfg(test)]
mod tests;
