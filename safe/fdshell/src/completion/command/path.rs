//! `PATH` probing for the command provider: list each segment through
//! the shared `DirCache`, then accept only executable regular files.
//!
//! Each segment is opened with `openat2` (`O_DIRECTORY`) relative to
//! the pinned cwd, exactly as `completion::path` opens a directory;
//! absolute segments ignore the base in the kernel. An empty segment —
//! including an empty `PATH`, which is one empty segment — is `.`.
//! A segment that fails to open, or contains a NUL byte, yields no
//! candidates and the scan continues. Probing uses `statx` with
//! flags `0`, following symlinks as command resolution does, and a
//! mode-bit test: any `x` bit on a regular file. Directories are
//! excluded even with the `x` bit set. Probing is per (segment, name)
//! occurrence; de-duplication happens later, in `rank`.

use alloc::vec::Vec;
use core::cell::RefCell;

use sys::fcntl::O_DIRECTORY;
use sys::openat2::{OpenHow, openat2};
use sys::stat::{S_IFMT, S_IFREG, S_IXGRP, S_IXOTH, S_IXUSR};
use sys::statx::statx;
use sys::{AtFd, LocalFd, ShortCStr};

use super::super::cache::source::LocalFdSource;
use super::super::cache::{DirCache, ListingEntry};

/// Executable regular-file names in every segment, in `PATH` order and
/// listing order within a segment.
pub(super) fn collect(
    path: &[u8],
    cwd: &Option<LocalFd>,
    cache: &RefCell<DirCache>,
) -> Vec<Vec<u8>> {
    let mut out: Vec<Vec<u8>> = Vec::new();
    for segment in path.split(|byte| *byte == b':') {
        collect_segment(segment, cwd, cache, &mut out);
    }
    out
}

fn collect_segment(
    segment: &[u8],
    cwd: &Option<LocalFd>,
    cache: &RefCell<DirCache>,
    out: &mut Vec<Vec<u8>>,
) {
    let Some(dir) = open_segment(segment, cwd) else {
        return;
    };
    for entry in lookup(cache, &dir) {
        if executable(&dir, &entry.name) {
            out.push(entry.name);
        }
    }
}

fn open_segment(segment: &[u8], cwd: &Option<LocalFd>) -> Option<LocalFd> {
    let base = cwd.as_ref().map_or(AtFd::cwd(), AtFd::from);
    if segment.is_empty() {
        return open_at(base, c".");
    }
    let Ok(name) = ShortCStr::from_slice(segment) else {
        return None;
    };
    open_at(base, name.export())
}

fn open_at<P: AsRef<core::ffi::CStr>>(base: AtFd<'_>, name: P) -> Option<LocalFd> {
    openat2(base, name, &OpenHow::new(O_DIRECTORY as u64, 0)).ok()
}

fn lookup(cache: &RefCell<DirCache>, fd: &LocalFd) -> Vec<ListingEntry> {
    let mut source = LocalFdSource::new(fd);
    cache.borrow_mut().lookup(&mut source)
}

fn executable(dir: &LocalFd, name: &[u8]) -> bool {
    let Ok(name) = ShortCStr::from_slice(name) else {
        return false;
    };
    let exported = name.export();
    let Ok(stat) = statx(dir.at(), exported.as_ref(), 0) else {
        return false;
    };
    (stat.mode & S_IFMT) == S_IFREG && stat.mode & (S_IXUSR | S_IXGRP | S_IXOTH) != 0
}

#[cfg(test)]
mod tests;
