#![allow(clippy::unwrap_used)]

use alloc::vec::Vec;

use super::{ctrl_c, expand, named, octal_digit};

/// `named` answers the next index past the two-byte escape, whatever the
/// start: the `i + 2` the output-only rows see only at `i == 0`.
#[test]
fn named_advances_past_its_escape_from_any_start() {
    let mut out = Vec::new();
    assert_eq!(super::emit(b"a\\nb", 1, &mut out, b'n'), (3, false));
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

/// Every named escape mid-string: passing `i + 1` to `named` would skip
/// the byte after the escape, so each row needs a trailing byte.
#[test]
fn named_escapes_mid_string_keep_the_following_byte() {
    for (input, want) in [
        (b"a\\ab".as_slice(), [b'a', 0x07, b'b'].as_slice()),
        (b"a\\bb".as_slice(), [b'a', 0x08, b'b'].as_slice()),
        (b"a\\eb".as_slice(), [b'a', 0x1b, b'b'].as_slice()),
        (b"a\\Eb".as_slice(), [b'a', 0x1b, b'b'].as_slice()),
        (b"a\\fb".as_slice(), [b'a', 0x0c, b'b'].as_slice()),
        (b"a\\rb".as_slice(), [b'a', 0x0d, b'b'].as_slice()),
        (b"a\\tb".as_slice(), [b'a', 0x09, b'b'].as_slice()),
        (b"a\\vb".as_slice(), [b'a', 0x0b, b'b'].as_slice()),
        (b"a\\\\b".as_slice(), [b'a', b'\\', b'b'].as_slice()),
    ] {
        assert_eq!(expand(input), want, "{input:?}");
    }
}

/// The walk's named and control escapes at non-zero starts through the
/// public surface.
#[test]
fn escapes_at_nonzero_starts_advance_correctly() {
    assert_eq!(expand(b"a\\cb"), [b'a', 0x02]);
    assert_eq!(expand(b"ab\\c?cd"), [b'a', b'b', 0x7f, b'c', b'd']);
    assert_eq!(expand(b"\\7"), [0x07]);
}
