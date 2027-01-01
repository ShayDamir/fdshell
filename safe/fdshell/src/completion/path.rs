//! The file/path provider: answers a path word from a pinned directory.
//! LESSONS: "A path provider resolves through a pinned dirfd"
//!
//! The word is split at its last `/`; the directory part is opened with
//! `openat2` relative to the pinned cwd dirfd (or `AT_FDCWD` when none was
//! handed in), so no path string is ever re-resolved and no `/proc/self/fd`
//! round-trip happens. The listing comes from the shared `DirCache` over a
//! `LocalFdSource`; any open failure is "no candidates", the trait's
//! infallible contract. Only `d_type` decides the append character, so
//! `DT_UNKNOWN` and symlinks get a space, not a slash.

mod render;
mod split;

use alloc::vec::Vec;
use core::cell::RefCell;
use core::ffi::CStr;

use sys::fcntl::O_DIRECTORY;
use sys::openat2::{OpenHow, openat2};
use sys::{AtFd, LocalFd, ShortCStr};

use super::Provider;
use super::cache::source::LocalFdSource;
use super::cache::{DirCache, ListingEntry};

pub(crate) struct Path {
    cwd: Option<LocalFd>,
    cache: RefCell<DirCache>,
}

impl Path {
    pub(crate) fn new(cwd: Option<LocalFd>) -> Self {
        Self {
            cwd,
            cache: RefCell::new(DirCache::default()),
        }
    }
}

impl Provider for Path {
    fn candidates(&self, _buffer: &[u8], _cursor: usize, word: &[u8]) -> Vec<Vec<u8>> {
        candidates_from(self.cwd.as_ref(), &mut self.cache.borrow_mut(), word)
    }
}

/// Candidates for `word` relative to the pinned `root` (or the process cwd
/// when `root` is `None`), through the shared `DirCache`. The companion
/// server owns a `DirCache` and calls this over the dirfd handed to it at
/// launch, so its hidden-file gating, `d_type` append rule and caps match
/// this provider by construction. An absolute word still resolves through
/// `openat2`, which ignores the dirfd for absolute names — the same
/// inherited semantics `Path` has, kept deliberately.
pub(crate) fn candidates_from(
    root: Option<&LocalFd>,
    cache: &mut DirCache,
    word: &[u8],
) -> Vec<Vec<u8>> {
    let split = split::split(word);
    let Some(dir) = open_dir(root, &split) else {
        return Vec::new();
    };
    let listing = lookup(cache, dir.fd());
    render::render(split.prefix, split.fragment, &listing)
}

fn lookup(cache: &mut DirCache, fd: &LocalFd) -> Vec<ListingEntry> {
    let mut source = LocalFdSource::new(fd);
    cache.lookup(&mut source)
}

fn base(root: Option<&LocalFd>) -> AtFd<'_> {
    root.map_or(AtFd::cwd(), AtFd::from)
}

fn open_dir<'a>(root: Option<&'a LocalFd>, split: &split::Split<'_>) -> Option<Dir<'a>> {
    match split.dir_part {
        None => match root {
            Some(fd) => Some(Dir::Borrowed(fd)),
            None => open_at(AtFd::cwd(), c".").map(Dir::Owned),
        },
        Some([]) => open_at(base(root), c"/").map(Dir::Owned),
        Some(part) => {
            let Ok(name) = ShortCStr::from_slice(part) else {
                return None;
            };
            open_at(base(root), name.export()).map(Dir::Owned)
        }
    }
}

fn open_at<P: AsRef<CStr>>(base: AtFd<'_>, name: P) -> Option<LocalFd> {
    openat2(base, name, &OpenHow::new(O_DIRECTORY as u64, 0)).ok()
}

enum Dir<'a> {
    Owned(LocalFd),
    Borrowed(&'a LocalFd),
}

impl Dir<'_> {
    fn fd(&self) -> &LocalFd {
        match self {
            Dir::Owned(fd) => fd,
            Dir::Borrowed(fd) => fd,
        }
    }
}

#[cfg(test)]
mod tests;
