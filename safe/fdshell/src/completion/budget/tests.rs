#![allow(clippy::unwrap_used)]

use alloc::vec::Vec;

use super::{
    MAX_CACHED_DIRS, MAX_CANDIDATES, MAX_DIR_ENTRIES, MAX_FRAME_BYTES, MAX_HISTORY_ENTRIES,
    MAX_SPEC_BYTES, MAX_SPEC_FLAGS, MAX_SPEC_VALUES, MAX_SPECS, truncate_to,
};

#[test]
fn caps_are_the_pinned_values() {
    assert_eq!(MAX_CANDIDATES, 100);
    assert_eq!(MAX_DIR_ENTRIES, 1024);
    assert_eq!(MAX_HISTORY_ENTRIES, 1000);
    assert_eq!(MAX_CACHED_DIRS, 16);
    assert_eq!(MAX_FRAME_BYTES, 64 * 1024);
    assert_eq!(MAX_SPEC_BYTES, 64 * 1024);
    assert_eq!(MAX_SPECS, 64);
    assert_eq!(MAX_SPEC_FLAGS, 32);
    assert_eq!(MAX_SPEC_VALUES, 64);
}

#[test]
fn below_the_cap_is_unchanged() {
    let mut items = alloc::vec![1, 2];
    truncate_to(&mut items, 3);
    assert_eq!(items, alloc::vec![1, 2]);
}

#[test]
fn exactly_at_the_cap_is_unchanged() {
    let mut items = alloc::vec![1, 2, 3];
    truncate_to(&mut items, 3);
    assert_eq!(items, alloc::vec![1, 2, 3]);
}

#[test]
fn above_the_cap_is_cut_to_the_cap_keeping_the_first() {
    let mut items = alloc::vec![1, 2, 3, 4];
    truncate_to(&mut items, 3);
    assert_eq!(items, alloc::vec![1, 2, 3]);
}

#[test]
fn a_zero_cap_empties() {
    let mut items = alloc::vec![1, 2];
    truncate_to(&mut items, 0);
    assert_eq!(items, Vec::<i32>::new());
}
