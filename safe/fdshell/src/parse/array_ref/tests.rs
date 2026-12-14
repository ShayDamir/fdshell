#![allow(clippy::unwrap_used)]
use sys::ShortCStr;

use super::{Subscript, split_element_ref, split_index_ref, split_subscript};

fn s(b: &[u8]) -> ShortCStr {
    ShortCStr::from_vec(b.to_vec()).unwrap()
}

#[test]
fn the_positive_subscript_reads_both_ways() {
    // The fd namespace keeps its positive-only reader (`parse/detect.rs`,
    // `parse/capture.rs`); the string array's reader takes the subscript.
    assert_eq!(
        split_index_ref(&s(b"a[12]")),
        Some((s(b"a"), 12)),
        "fd namespace"
    );
    assert_eq!(
        split_subscript(&s(b"a[12]")),
        Some((s(b"a"), Subscript::Pos(12)))
    );
}

#[test]
fn the_negative_subscript_counts_from_the_end() {
    // bash: `a=(b c); echo "${a[-1]}"` → `c` (task #532).
    assert_eq!(
        split_subscript(&s(b"a[-1]")),
        Some((s(b"a"), Subscript::Neg(1)))
    );
    // The fd namespace never accepted it, and still does not.
    assert_eq!(split_index_ref(&s(b"a[-1]")), None);
}

#[test]
fn a_tail_that_is_not_a_subscript_is_no_shape() {
    for tail in ["a[x]", "a[]", "a[1]x", "a[", "a]1", "[-1]", "a[1][2]"] {
        let name = s(tail.as_bytes());
        assert_eq!(split_subscript(&name), None, "{tail}");
        assert_eq!(split_index_ref(&name), None, "{tail}");
    }
}

#[test]
fn the_percent_twin_keeps_its_own_rule() {
    assert_eq!(
        split_element_ref(&s("arr[%src]".as_bytes())),
        Some((s(b"arr"), s(b"src")))
    );
    assert_eq!(split_element_ref(&s(b"arr[x]")), None);
    assert_eq!(split_element_ref(&s(b"arr[]")), None);
    // A negative is not a `%` source.
    assert_eq!(split_element_ref(&s(b"arr[-1]")), None);
}

#[test]
fn a_subscript_resolves_against_the_element_count() {
    assert_eq!(Subscript::Pos(3).resolve(9), Some(3));
    assert_eq!(Subscript::Neg(1).resolve(2), Some(1));
    assert_eq!(Subscript::Neg(2).resolve(2), Some(0));
    // Past the start: the reader's unresolved reading (bash `bad array subscript`).
    assert_eq!(Subscript::Neg(3).resolve(2), None);
    assert_eq!(Subscript::Neg(1).resolve(0), None);
}
