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
        let split = split::split(word);
        let Some(dir) = self.open_dir(&split) else {
            return Vec::new();
        };
        let listing = self.lookup(dir.fd());
        render::render(split.prefix, split.fragment, &listing)
    }
}

impl Path {
    fn lookup(&self, fd: &LocalFd) -> Vec<ListingEntry> {
        let mut source = LocalFdSource::new(fd);
        self.cache.borrow_mut().lookup(&mut source)
    }

    fn base(&self) -> AtFd<'_> {
        self.cwd.as_ref().map_or(AtFd::cwd(), AtFd::from)
    }

    fn open_dir(&self, split: &split::Split<'_>) -> Option<Dir<'_>> {
        match split.dir_part {
            None => match &self.cwd {
                Some(fd) => Some(Dir::Borrowed(fd)),
                None => open_at(AtFd::cwd(), c".").map(Dir::Owned),
            },
            Some([]) => open_at(self.base(), c"/").map(Dir::Owned),
            Some(part) => {
                let Ok(name) = ShortCStr::from_slice(part) else {
                    return None;
                };
                open_at(self.base(), name.export()).map(Dir::Owned)
            }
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
