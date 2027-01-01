#![allow(clippy::unwrap_used)]

use alloc::string::ToString;

use super::*;

#[test]
fn negative_is_none() {
    assert_eq!(PinnedFd::new(-1), None);
    assert_eq!(PinnedFd::new(i32::MIN), None);
}

#[test]
fn zero_and_positive_are_some() {
    assert_eq!(PinnedFd::new(0), Some(PinnedFd(0)));
    assert_eq!(PinnedFd::new(42), Some(PinnedFd(42)));
    assert_eq!(PinnedFd::new(i32::MAX), Some(PinnedFd(i32::MAX)));
}

#[test]
fn as_raw_round_trips() {
    for raw in [0, 1, 3, 42, 4096, i32::MAX] {
        assert_eq!(PinnedFd::new(raw).unwrap().as_raw(), raw);
    }
}

#[test]
fn display_is_decimal() {
    assert_eq!(PinnedFd::new(0).unwrap().to_string(), "0");
    assert_eq!(PinnedFd::new(42).unwrap().to_string(), "42");
}

#[test]
fn equality_is_by_number() {
    assert_eq!(PinnedFd::new(7).unwrap(), PinnedFd::new(7).unwrap());
    assert_ne!(PinnedFd::new(7).unwrap(), PinnedFd::new(8).unwrap());
}
