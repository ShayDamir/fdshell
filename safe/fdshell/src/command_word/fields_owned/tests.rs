#![allow(clippy::unwrap_used)]

use alloc::vec;
use alloc::vec::Vec;

use super::split_rest;

/// `split_rest` moves exactly the entries at or past `consumed`, clamped
/// to the list's end: a consumed count at or past the end yields empty
/// and leaves the list untouched.
#[test]
fn split_rest_moves_the_tail_and_clamps() {
    let mut v = vec![1, 2, 3];
    assert_eq!(split_rest(&mut v, 2), vec![3]);
    assert_eq!(v, vec![1, 2]);
    let mut v = vec![1, 2, 3];
    assert_eq!(split_rest(&mut v, 3), Vec::<i32>::new());
    assert_eq!(v, vec![1, 2, 3]);
    let mut v = vec![1, 2, 3];
    assert_eq!(split_rest(&mut v, 99), Vec::<i32>::new());
    assert_eq!(v, vec![1, 2, 3]);
}
