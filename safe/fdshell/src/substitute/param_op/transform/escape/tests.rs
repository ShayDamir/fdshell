#![allow(clippy::unwrap_used)]

use super::expand;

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
