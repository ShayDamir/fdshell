//! The directory-listing cache: names plus `d_type` only, keyed by the
//! pinned directory's identity and freshness, evicted least-recently-used.
//! A performance cache, not a correctness guarantee — a rename that keeps
//! `mtime`/`size` is indistinguishable from an `fstat` alone.

pub(crate) mod scan;
pub(crate) mod source;

use alloc::vec::Vec;

use sys::stat::FileStat;

use crate::completion::budget::MAX_CACHED_DIRS;

/// One directory entry as cached: the owned name and the kernel `d_type`,
/// verbatim (`0` / `DT_UNKNOWN` included). No path string is ever stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ListingEntry {
    pub(crate) name: Vec<u8>,
    pub(crate) d_type: u8,
}

/// Cache identity and freshness: the fd number, plus `dev`/`ino` (fd numbers
/// are reused after close) and the `mtime`/`size` freshness pair. Any field
/// mismatch is a stale entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DirKey {
    pub(crate) fd: i32,
    pub(crate) dev: u64,
    pub(crate) ino: u64,
    pub(crate) mtime: i64,
    pub(crate) mtime_nsec: i64,
    pub(crate) size: u64,
}

impl DirKey {
    /// The key for one `fstat` answer on the source's fd.
    pub(crate) fn from_stat(fd: i32, stat: &FileStat) -> Self {
        Self {
            fd,
            dev: stat.dev,
            ino: stat.ino,
            mtime: stat.mtime,
            mtime_nsec: stat.mtime_nsec,
            size: stat.size,
        }
    }
}

/// One stored listing. `entries` are most-recently-used first.
struct Stored {
    key: DirKey,
    entries: Vec<ListingEntry>,
}

/// The cache: a `Vec` of at most `MAX_CACHED_DIRS` listings, front first.
/// Linear search is deliberate — 16 entries need no hash table in a
/// `no_std` crate, and the order is directly testable.
#[derive(Default)]
pub(crate) struct DirCache {
    stored: Vec<Stored>,
}

impl DirCache {
    /// A hit moves the entry to the front and returns a clone. A miss
    /// evicts a stale listing for the same `dev`/`ino` and returns `None`.
    pub(crate) fn cached(&mut self, key: &DirKey) -> Option<Vec<ListingEntry>> {
        if let Some(pos) = self.stored.iter().position(|stored| &stored.key == key) {
            let stored = self.stored.remove(pos);
            let found = stored.entries.clone();
            self.stored.insert(0, stored);
            return Some(found);
        }
        if let Some(pos) = self
            .stored
            .iter()
            .position(|stored| stored.key.dev == key.dev && stored.key.ino == key.ino)
        {
            self.stored.remove(pos);
        }
        None
    }

    /// Store a listing at the front, replacing any listing for the same
    /// `dev`/`ino`, and evict from the back past `MAX_CACHED_DIRS`.
    pub(crate) fn insert(&mut self, key: DirKey, entries: Vec<ListingEntry>) {
        if let Some(pos) = self
            .stored
            .iter()
            .position(|stored| stored.key.dev == key.dev && stored.key.ino == key.ino)
        {
            self.stored.remove(pos);
        }
        self.stored.insert(0, Stored { key, entries });
        while self.stored.len() > MAX_CACHED_DIRS {
            self.stored.pop();
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.stored.len()
    }
}

#[cfg(test)]
mod tests;
