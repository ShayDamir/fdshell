#![allow(clippy::unwrap_used)]

use alloc::vec::Vec;

use super::{DirCache, DirKey, ListingEntry};
use crate::completion::budget::MAX_CACHED_DIRS;

fn key(ino: u64) -> DirKey {
    DirKey {
        fd: 3,
        dev: 1,
        ino,
        mtime: 10,
        mtime_nsec: 1,
        size: 40,
    }
}

fn entry(name: &[u8]) -> ListingEntry {
    ListingEntry {
        name: name.to_vec(),
        d_type: 8,
    }
}

#[test]
fn a_miss_answers_none_and_stores_nothing() {
    let mut cache = DirCache::default();
    assert_eq!(cache.cached(&key(1)), None);
    assert_eq!(cache.len(), 0);
}

#[test]
fn insert_then_cached_returns_the_listing() {
    let mut cache = DirCache::default();
    cache.insert(key(1), alloc::vec![entry(b"a")]);
    assert_eq!(cache.cached(&key(1)), Some(alloc::vec![entry(b"a")]));
    assert_eq!(cache.len(), 1);
}

#[test]
fn a_changed_freshness_field_is_stale_and_evicted() {
    let mut cache = DirCache::default();
    cache.insert(key(1), alloc::vec![entry(b"a")]);
    let mut stale = key(1);
    stale.mtime_nsec = 2;
    assert_eq!(cache.cached(&stale), None);
    assert_eq!(cache.len(), 0);
}

#[test]
fn a_different_inode_misses_without_evicting() {
    let mut cache = DirCache::default();
    cache.insert(key(1), alloc::vec![entry(b"a")]);
    assert_eq!(cache.cached(&key(2)), None);
    assert_eq!(cache.len(), 1);
    assert_eq!(cache.cached(&key(1)), Some(alloc::vec![entry(b"a")]));
}

#[test]
fn insert_replaces_the_same_inode_and_keeps_others() {
    let mut cache = DirCache::default();
    cache.insert(key(1), alloc::vec![entry(b"old")]);
    cache.insert(key(2), alloc::vec![entry(b"b")]);
    cache.insert(key(1), alloc::vec![entry(b"new")]);
    assert_eq!(cache.len(), 2);
    assert_eq!(cache.cached(&key(1)), Some(alloc::vec![entry(b"new")]));
    assert_eq!(cache.cached(&key(2)), Some(alloc::vec![entry(b"b")]));
}

#[test]
fn eviction_at_capacity_drops_the_least_recently_used() {
    let mut cache = DirCache::default();
    for ino in 1..=(MAX_CACHED_DIRS as u64) {
        cache.insert(key(ino), alloc::vec![entry(b"x")]);
    }
    assert_eq!(cache.len(), MAX_CACHED_DIRS);
    cache.insert(key(MAX_CACHED_DIRS as u64 + 1), alloc::vec![entry(b"new")]);
    assert_eq!(cache.len(), MAX_CACHED_DIRS);
    // `1` was inserted first and never touched: it is the back.
    assert_eq!(cache.cached(&key(1)), None);
    assert_eq!(
        cache.cached(&key(MAX_CACHED_DIRS as u64)),
        Some(alloc::vec![entry(b"x")])
    );
}

#[test]
fn a_hit_protects_from_eviction_proving_lru_over_fifo() {
    let mut cache = DirCache::default();
    for ino in 1..=(MAX_CACHED_DIRS as u64) {
        cache.insert(key(ino), alloc::vec![entry(b"x")]);
    }
    // Touch `1`: now `2` is least-recently-used, `1` is front.
    assert!(cache.cached(&key(1)).is_some());
    cache.insert(key(MAX_CACHED_DIRS as u64 + 1), alloc::vec![entry(b"new")]);
    assert_eq!(cache.cached(&key(2)), None);
    assert_eq!(cache.cached(&key(1)), Some(alloc::vec![entry(b"x")]));
}

#[test]
fn an_empty_listing_is_a_hit_not_a_miss() {
    let mut cache = DirCache::default();
    cache.insert(key(1), Vec::new());
    assert_eq!(cache.cached(&key(1)), Some(Vec::new()));
}
