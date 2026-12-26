#![allow(clippy::unwrap_used)]

//! Helper-level pins for the raw-text fold: each row feeds `fold_pairs` the
//! body the program hands it and asserts the helper's **own** answer (the
//! bash rows live in `tests/arith.rs`).

use alloc::borrow::Cow;
use alloc::vec::Vec;

use super::fold_pairs;

fn fold(input: &[u8]) -> Vec<u8> {
    fold_pairs(input).into_owned()
}

#[test]
fn fold_pairs_drops_unquoted_pairs_and_keeps_quoted_ones() {
    let cases: &[(&[u8], &[u8])] = &[
        (b"1+\\\n2", b"1+2"),
        (b"1\\\n2", b"12"),
        (b"1+\\\n", b"1+"),
        // An escaped backslash is consumed as a pair, so the newline
        // behind it is whitespace, not a pair.
        (b"1\\\\\n2", b"1\\\\\n2"),
        // A backslash not followed by a newline is kept verbatim.
        (b"1\\2", b"1\\2"),
        (b"1\\", b"1\\"),
        // An escaped quote does not open a quoted region.
        (b"x\\'1+\\\n2", b"x\\'1+2"),
        // Single-quoted pairs are literal; the pair after the closer folds.
        (b"'1+\\\n2'", b"'1+\\\n2'"),
        (b"'a'1+\\\n2", b"'a'1+2"),
        // Double-quoted pairs belong to the inner shell; the pair after
        // the closer folds.
        (b"\"1+\\\n2\"", b"\"1+\\\n2\""),
        (b"\"a\"1+\\\n2", b"\"a\"1+2"),
        // An escaped quote inside double quotes does not close the region.
        (b"\"a\\\"b", b"\"a\\\"b"),
        // A trailing backslash inside double quotes is kept verbatim.
        (b"\"a\\", b"\"a\\"),
        // An escaped quote keeps the region open, so the pair behind it
        // stays literal instead of folding.
        (b"\"a\\\"1+\\\n2\"", b"\"a\\\"1+\\\n2\""),
        // A plain newline after a non-backslash byte is kept, not folded.
        (b"1+\n2", b"1+\n2"),
    ];
    for (input, expected) in cases {
        assert_eq!(&fold(input), expected, "input: {input:?}");
    }
}

#[test]
fn fold_pairs_borrows_bodies_without_a_backslash() {
    let body: &[u8] = b"1+2";
    assert!(matches!(fold_pairs(body), Cow::Borrowed(_)));
    assert!(matches!(fold_pairs(b"1\\2"), Cow::Owned(_)));
}
