#![allow(clippy::unwrap_used)]

use alloc::ffi::CString;
use alloc::vec::Vec;

use super::super::source::{DirSource, LocalFdSource};
use super::super::{DirCache, ListingEntry};
use crate::completion::budget::MAX_CACHED_DIRS;
use crate::completion::budget::MAX_DIR_ENTRIES;
use sys::SyscallError;
use sys::stat::FileStat;

fn entry(name: &[u8]) -> ListingEntry {
    ListingEntry {
        name: name.to_vec(),
        d_type: 8,
    }
}

fn base_stat() -> FileStat {
    FileStat {
        ino: 1,
        mode: 0,
        uid: 0,
        gid: 0,
        dev: 1,
        rdev: 0,
        size: 40,
        atime: 0,
        atime_nsec: 0,
        mtime: 10,
        mtime_nsec: 1,
    }
}

struct Fake {
    stat: FileStat,
    fd: i32,
    batches: Vec<Vec<ListingEntry>>,
    next: usize,
    stat_calls: usize,
    open_calls: usize,
    batch_calls: usize,
    close_calls: usize,
    fail_stat: bool,
    fail_open: bool,
    fail_batch_at: Option<usize>,
}

impl Fake {
    fn new(batches: Vec<Vec<ListingEntry>>) -> Self {
        Self {
            stat: base_stat(),
            fd: 3,
            batches,
            next: 0,
            stat_calls: 0,
            open_calls: 0,
            batch_calls: 0,
            close_calls: 0,
            fail_stat: false,
            fail_open: false,
            fail_batch_at: None,
        }
    }
}

impl DirSource for Fake {
    fn fd(&self) -> i32 {
        self.fd
    }

    fn stat(&mut self) -> Result<FileStat, SyscallError> {
        self.stat_calls += 1;
        if self.fail_stat {
            return Err(SyscallError::EBADF("fake stat"));
        }
        let s = &self.stat;
        Ok(FileStat {
            ino: s.ino,
            mode: s.mode,
            uid: s.uid,
            gid: s.gid,
            dev: s.dev,
            rdev: s.rdev,
            size: s.size,
            atime: s.atime,
            atime_nsec: s.atime_nsec,
            mtime: s.mtime,
            mtime_nsec: s.mtime_nsec,
        })
    }

    fn open_reader(&mut self) -> Result<(), SyscallError> {
        self.open_calls += 1;
        if self.fail_open {
            return Err(SyscallError::EBADF("fake open"));
        }
        self.next = 0;
        Ok(())
    }

    fn next_batch(&mut self) -> Result<Option<Vec<ListingEntry>>, SyscallError> {
        self.batch_calls += 1;
        if self.fail_batch_at == Some(self.next) {
            return Err(SyscallError::EIO("fake batch"));
        }
        let Some(batch) = self.batches.get(self.next).cloned() else {
            return Ok(None);
        };
        self.next += 1;
        Ok(Some(batch))
    }

    fn close_reader(&mut self) {
        self.close_calls += 1;
    }
}

fn one_batch() -> Vec<Vec<ListingEntry>> {
    alloc::vec![alloc::vec![entry(b"a"), entry(b"b")]]
}

#[test]
fn a_hit_avoids_a_second_read() {
    let mut cache = DirCache::default();
    let mut fake = Fake::new(one_batch());
    assert_eq!(
        cache.lookup(&mut fake),
        alloc::vec![entry(b"a"), entry(b"b")]
    );
    assert_eq!(fake.batch_calls, 2);
    assert_eq!(fake.open_calls, 1);
    assert_eq!(
        cache.lookup(&mut fake),
        alloc::vec![entry(b"a"), entry(b"b")]
    );
    assert_eq!(fake.batch_calls, 2);
    assert_eq!(fake.open_calls, 1);
    assert_eq!(fake.stat_calls, 2);
    assert_eq!(fake.close_calls, 1);
}

#[test]
fn changing_any_key_field_invalidates() {
    for field in 0..6 {
        let mut cache = DirCache::default();
        let mut fake = Fake::new(one_batch());
        assert_eq!(cache.lookup(&mut fake).len(), 2);
        match field {
            0 => fake.stat.mtime += 1,
            1 => fake.stat.mtime_nsec += 1,
            2 => fake.stat.size += 1,
            3 => fake.stat.dev += 1,
            4 => fake.stat.ino += 1,
            _ => fake.fd += 1,
        }
        assert_eq!(cache.lookup(&mut fake).len(), 2);
        assert_eq!(fake.batch_calls, 4, "field {field} should rescan");
    }
}

#[test]
fn eviction_at_capacity_drops_the_oldest_key() {
    let mut cache = DirCache::default();
    let mut fake = Fake::new(one_batch());
    for ino in 1..=(MAX_CACHED_DIRS as u64) {
        fake.stat.ino = ino;
        cache.lookup(&mut fake);
    }
    fake.stat.ino = MAX_CACHED_DIRS as u64 + 1;
    cache.lookup(&mut fake);
    assert_eq!(cache.len(), MAX_CACHED_DIRS);
    fake.stat.ino = 1;
    let before = fake.batch_calls;
    cache.lookup(&mut fake);
    assert_eq!(fake.batch_calls, before + 2, "evicted key rescans");
    fake.stat.ino = MAX_CACHED_DIRS as u64;
    let before = fake.batch_calls;
    cache.lookup(&mut fake);
    assert_eq!(fake.batch_calls, before, "survivor hits");
}

#[test]
fn a_hit_protects_from_eviction_in_lookup() {
    let mut cache = DirCache::default();
    let mut fake = Fake::new(one_batch());
    for ino in 1..=(MAX_CACHED_DIRS as u64) {
        fake.stat.ino = ino;
        cache.lookup(&mut fake);
    }
    fake.stat.ino = 1;
    cache.lookup(&mut fake);
    fake.stat.ino = MAX_CACHED_DIRS as u64 + 1;
    cache.lookup(&mut fake);
    fake.stat.ino = 2;
    let before = fake.batch_calls;
    cache.lookup(&mut fake);
    assert_eq!(fake.batch_calls, before + 2, "now-least-recent rescans");
    fake.stat.ino = 1;
    let before = fake.batch_calls;
    cache.lookup(&mut fake);
    assert_eq!(fake.batch_calls, before, "touched key hits");
}

#[test]
fn the_scan_cap_stops_reading_and_truncates() {
    let mut batch = Vec::new();
    for _ in 0..600 {
        batch.push(entry(b"x"));
    }
    let mut cache = DirCache::default();
    let mut fake = Fake::new(alloc::vec![batch.clone(), batch.clone(), batch]);
    let found = cache.lookup(&mut fake);
    assert_eq!(found.len(), MAX_DIR_ENTRIES);
    assert_eq!(fake.batch_calls, 2, "no batch past the cap");
    let before = fake.batch_calls;
    assert_eq!(cache.lookup(&mut fake).len(), MAX_DIR_ENTRIES);
    assert_eq!(fake.batch_calls, before, "truncated listing is cached");
}

#[test]
fn dot_entries_do_not_consume_the_cap() {
    let mut batch = Vec::new();
    for _ in 0..2000 {
        batch.push(entry(b"."));
        batch.push(entry(b".."));
    }
    batch.push(entry(b"a"));
    let mut cache = DirCache::default();
    let mut fake = Fake::new(alloc::vec![batch]);
    assert_eq!(cache.lookup(&mut fake), alloc::vec![entry(b"a")]);
}

#[test]
fn a_stat_failure_scans_uncached() {
    let mut cache = DirCache::default();
    let mut fake = Fake::new(one_batch());
    fake.fail_stat = true;
    assert_eq!(
        cache.lookup(&mut fake),
        alloc::vec![entry(b"a"), entry(b"b")]
    );
    assert_eq!(cache.len(), 0);
    cache.lookup(&mut fake);
    assert_eq!(fake.batch_calls, 4, "uncached scan repeats");
}

#[test]
fn a_stat_and_open_failure_answers_empty() {
    let mut cache = DirCache::default();
    let mut fake = Fake::new(one_batch());
    fake.fail_stat = true;
    fake.fail_open = true;
    assert_eq!(cache.lookup(&mut fake), Vec::new());
    assert_eq!(fake.close_calls, 1);
}

#[test]
fn an_open_failure_on_the_keyed_path_answers_empty_and_caches_nothing() {
    let mut cache = DirCache::default();
    let mut fake = Fake::new(one_batch());
    fake.fail_open = true;
    assert_eq!(cache.lookup(&mut fake), Vec::new());
    assert_eq!(cache.len(), 0);
    assert_eq!(fake.close_calls, 1);
}

#[test]
fn a_batch_failure_returns_the_partial_listing_and_caches_nothing() {
    let mut cache = DirCache::default();
    let mut fake = Fake::new(alloc::vec![
        alloc::vec![entry(b"a"), entry(b"b")],
        alloc::vec![entry(b"c")],
    ]);
    fake.fail_batch_at = Some(1);
    assert_eq!(
        cache.lookup(&mut fake),
        alloc::vec![entry(b"a"), entry(b"b")]
    );
    assert_eq!(cache.len(), 0);
    fake.fail_batch_at = None;
    assert_eq!(
        cache.lookup(&mut fake),
        alloc::vec![entry(b"a"), entry(b"b"), entry(b"c")]
    );
}

#[test]
fn a_first_batch_failure_answers_empty_and_caches_nothing() {
    let mut cache = DirCache::default();
    let mut fake = Fake::new(one_batch());
    fake.fail_batch_at = Some(0);
    assert_eq!(cache.lookup(&mut fake), Vec::new());
    assert_eq!(cache.len(), 0);
}

#[test]
fn an_empty_directory_is_cached() {
    let mut cache = DirCache::default();
    let mut fake = Fake::new(Vec::new());
    assert_eq!(cache.lookup(&mut fake), Vec::new());
    assert_eq!(cache.lookup(&mut fake), Vec::new());
    assert_eq!(fake.batch_calls, 1);
    assert_eq!(fake.stat_calls, 2);
}

#[test]
fn d_type_is_stored_verbatim_including_zero() {
    let mut cache = DirCache::default();
    let mut fake = Fake::new(alloc::vec![alloc::vec![ListingEntry {
        name: b"mystery".to_vec(),
        d_type: 0,
    }]]);
    let found = cache.lookup(&mut fake);
    assert_eq!(found.len(), 1);
    assert_eq!(found.first().map(|e| e.d_type), Some(0));
}

#[test]
fn a_real_directory_lists_the_same_through_the_cache() {
    let guard = testutil::scratch("cache-scan");
    std::fs::write(guard.join("alpha"), b"").unwrap();
    std::fs::write(guard.join("beta"), b"").unwrap();
    let fd = sys::openat2::open(
        CString::new(guard.to_str().unwrap()).unwrap(),
        sys::fcntl::O_DIRECTORY,
    )
    .unwrap();
    let mut cache = DirCache::default();
    let first = cache.lookup(&mut LocalFdSource::new(&fd));
    let second = cache.lookup(&mut LocalFdSource::new(&fd));
    assert_eq!(first, second);
    let mut names: Vec<&[u8]> = first.iter().map(|e| e.name.as_slice()).collect();
    names.sort_unstable();
    assert_eq!(names, alloc::vec![b"alpha".as_slice(), b"beta".as_slice()]);
}
