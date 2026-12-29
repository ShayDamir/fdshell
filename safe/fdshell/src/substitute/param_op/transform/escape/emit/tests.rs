#![allow(clippy::unwrap_used)]

use alloc::vec::Vec;

use super::{ctrl_c, emit, named, octal_digit};

/// `named` answers the next index past the two-byte escape, whatever the
/// start: the `i + 2` the output-only rows see only at `i == 0`.
#[test]
fn named_advances_past_its_escape_from_any_start() {
    let mut out = Vec::new();
    assert_eq!(emit(b"a\\nb", 1, &mut out, b'n'), (3, false));
    assert_eq!(out, b"\n");
    let mut out = Vec::new();
    assert_eq!(named(&mut out, 0x07, 5), (7, false));
    assert_eq!(out, [0x07]);
}

/// `\c` at a non-zero start, and `\c?` followed by more text: both the
/// index and the stop bit are observable only when something follows.
#[test]
fn ctrl_c_answers_from_a_nonzero_start() {
    let mut out = Vec::new();
    assert_eq!(ctrl_c(b"a\\cA", 1, &mut out), (4, false));
    assert_eq!(out, [0x01]);

    let mut out = Vec::new();
    assert_eq!(ctrl_c(b"\\c?x", 0, &mut out), (3, false));
    assert_eq!(out, [0x7f]);

    // A lone `\c` at the end stays literal and advances two.
    let mut out = Vec::new();
    assert_eq!(ctrl_c(b"a\\c", 1, &mut out), (3, false));
    assert_eq!(out, b"\\c");
}

/// The duplicate digit predicate answers `None` just outside the band,
/// including below `'0'` where the checked subtraction fails.
#[test]
fn octal_digit_answers_none_outside_the_band() {
    assert_eq!(octal_digit(b'7'), Some(7));
    assert_eq!(octal_digit(b'8'), None);
    assert_eq!(octal_digit(b'/'), None);
}
