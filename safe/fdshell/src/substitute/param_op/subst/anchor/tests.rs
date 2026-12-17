#![allow(clippy::unwrap_used)]

//! Helper-level pins for the anchored forms: each row feeds the helper the text
//! the program hands it and asserts the helper's **own** answer (the bash value
//! is in the row comment; the program-level rows live in
//! `tests/pattern_subst.rs`).

use alloc::string::String;

use super::{Anchor, apply, recognize};

/// The anchored substitution as text, every replacement byte unquoted.
fn sub(value: &[u8], pat: &[u8], rep: &[u8], anchor: Anchor) -> String {
    let out = apply(value, pat, &[], rep, &[], anchor).unwrap();
    String::from_utf8(out.as_bytes().unwrap().to_vec()).unwrap()
}

/// The anchor is the raw, unquoted byte behind a single `/` and nothing else:
/// `//` never anchors (measured `${v//%c/X}` keeps `%c` as pattern bytes), no
/// byte at all does not, and a quoted anchor byte is word data — the region
/// rule of `scan.rs` (bash `${v/'#a'/X}` → `abc`).
#[test]
fn the_anchor_is_the_unquoted_byte_behind_one_slash() {
    assert_eq!(recognize(Some(b'#'), false), Some(Anchor::Prefix));
    assert_eq!(recognize(Some(b'%'), false), Some(Anchor::Suffix));
    assert_eq!(recognize(Some(b'/'), false), None);
    assert_eq!(recognize(None, false), None);
    assert_eq!(recognize(Some(b'#'), true), None);
    assert_eq!(recognize(Some(b'%'), true), None);
}

/// `#` replaces the match at the value's start — the longest match there — and a
/// pattern that does not match at the anchor keeps the value whole
/// (bash `v=abc; ${v/#a/X}` → `Xbc`, `${v/#a*/X}` → `X`, `${v/#z/X}` → `abc`).
#[test]
fn the_prefix_anchor_matches_at_the_start() {
    assert_eq!(sub(b"abc", b"a", b"X", Anchor::Prefix), "Xbc");
    assert_eq!(sub(b"abc", b"a*", b"X", Anchor::Prefix), "X");
    assert_eq!(sub(b"abc", b"z", b"X", Anchor::Prefix), "abc");
    // An empty replacement deletes the anchored match.
    assert_eq!(sub(b"abc", b"a", b"", Anchor::Prefix), "bc");
}

/// `%` replaces the match anchored at the value's **end**: the earliest start
/// whose whole tail matches, so a pattern that only matches earlier stays whole
/// (bash `v=abc; ${v/%c/X}` → `abX`, `v=abcb; ${v/%b*/X}` → `aX`,
/// `${v/%a/X}` → `abc`).
#[test]
fn the_suffix_anchor_matches_at_the_end() {
    assert_eq!(sub(b"abc", b"c", b"X", Anchor::Suffix), "abX");
    assert_eq!(sub(b"abcb", b"b*", b"X", Anchor::Suffix), "aX");
    assert_eq!(sub(b"abc", b"a", b"X", Anchor::Suffix), "abc");
    assert_eq!(sub(b"abc", b"c", b"", Anchor::Suffix), "ab");
}

/// An empty pattern **inserts** at the anchor — the rule the unanchored family
/// does not have — and `&` splices as the empty match
/// (bash `v=abc; ${v/#/X}` → `Xabc`, `${v/%/X}` → `abcX`,
/// `${v/#/X&Y}` → `XYabc`, `v=; ${v/#/X}` → `X`).
#[test]
fn an_empty_pattern_inserts_at_the_anchor() {
    assert_eq!(sub(b"abc", b"", b"X", Anchor::Prefix), "Xabc");
    assert_eq!(sub(b"abc", b"", b"X", Anchor::Suffix), "abcX");
    assert_eq!(sub(b"", b"", b"X", Anchor::Prefix), "X");
    assert_eq!(sub(b"abc", b"", b"X&Y", Anchor::Prefix), "XYabc");
    assert_eq!(sub(b"abc", b"", b"X&Y", Anchor::Suffix), "abcXY");
}
