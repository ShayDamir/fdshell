//! `DirCache::lookup` over a `DirSource`: one `fstat` validates the key,
//! a hit returns the clone, a miss scans and stores — unless the scan
//! fails, in which case nothing is stored and providers still get an
//! answer. Never panics, never propagates an error.

use alloc::vec::Vec;

use sys::stat::FileStat;

use super::source::DirSource;
use super::{DirCache, DirKey, ListingEntry};
use crate::completion::budget::{MAX_DIR_ENTRIES, truncate_to};

impl DirCache {
    /// The listing for `source`'s directory, cached when keyable. A stat
    /// error scans uncached; an open error answers empty; a batch error
    /// answers what was gathered and caches nothing.
    pub(crate) fn lookup(&mut self, source: &mut dyn DirSource) -> Vec<ListingEntry> {
        match source.stat() {
            Ok(stat) => self.lookup_keyed(source, &stat),
            Err(_) => scan(source).0,
        }
    }

    fn lookup_keyed(&mut self, source: &mut dyn DirSource, stat: &FileStat) -> Vec<ListingEntry> {
        let key = DirKey::from_stat(source.fd(), stat);
        if let Some(hit) = self.cached(&key) {
            return hit;
        }
        let (entries, complete) = scan(source);
        if complete {
            self.insert(key, entries.clone());
        }
        entries
    }
}

/// Scan `source` to the end, the `MAX_DIR_ENTRIES` cap, or the first
/// error. The second return is whether the scan completed (end or cap):
/// only a complete scan may be cached.
fn scan(source: &mut dyn DirSource) -> (Vec<ListingEntry>, bool) {
    if source.open_reader().is_err() {
        source.close_reader();
        return (Vec::new(), false);
    }
    let mut entries = Vec::new();
    let mut complete = true;
    loop {
        if entries.len() >= MAX_DIR_ENTRIES {
            break;
        }
        match source.next_batch() {
            Ok(None) => break,
            Ok(Some(batch)) => collect(&mut entries, batch),
            Err(_) => {
                complete = false;
                break;
            }
        }
    }
    source.close_reader();
    truncate_to(&mut entries, MAX_DIR_ENTRIES);
    (entries, complete)
}

/// Append one batch, skipping `.`/`..`: they are never candidates and
/// must not consume the `MAX_DIR_ENTRIES` cap.
fn collect(entries: &mut Vec<ListingEntry>, batch: Vec<ListingEntry>) {
    for entry in batch {
        if entry.name != b"." && entry.name != b".." {
            entries.push(entry);
        }
    }
}

#[cfg(test)]
mod tests;
