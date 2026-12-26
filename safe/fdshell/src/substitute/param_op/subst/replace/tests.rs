#![allow(clippy::unwrap_used)]

//! Helper-level pins for the match walk and the `&` splice: each row feeds the
//! helper the text the program hands it and asserts the helper's **own** answer
//! (the bash value is in the row comment; the program-level rows live in
//! `tests/pattern_subst.rs`).

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::mask::MaskBit;

use super::{match_len, splice, substitute};

/// The substituted value as text, every replacement byte unquoted.
fn sub(value: &[u8], pat: &[u8], rep: &[u8], global: bool) -> String {
    let out = substitute(value, pat, &[], rep, &[], global).unwrap();
    String::from_utf8(out.as_bytes().unwrap().to_vec()).unwrap()
}

/// The longest match at a start wins, and `k > 0` is required — an empty
/// pattern matches nothing, which is what keeps the walk terminating
/// (bash `v=abc; ${v/}` → `abc`).
#[test]
fn the_longest_positive_match_wins() {
    assert_eq!(match_len(b"a", &[], b"abc", 0), Some(1));
    assert_eq!(match_len(b"a*", &[], b"abc", 0), Some(3));
    assert_eq!(match_len(b"*", &[], b"abc", 0), Some(3));
    assert_eq!(match_len(b"?c", &[], b"abc", 1), Some(2));
    assert_eq!(match_len(b"*b", &[], b"abc", 0), Some(2));
    assert_eq!(match_len(b"", &[], b"abc", 0), None);
    assert_eq!(match_len(b"z", &[], b"abc", 0), None);
    // A start past the last byte has no candidate at all.
    assert_eq!(match_len(b"a", &[], b"abc", 3), None);
    // A wildcard pattern completing only the empty tail is still `None`:
    // the `k > 0` floor, not the absence of a hit, decides it.
    assert_eq!(match_len(b"*", &[], b"abc", 3), None);
    assert_eq!(match_len(b"a*", &[], b"abc", 3), None);
}

/// The walk replaces and resumes **after** the match in the original: the
/// single spelling stops after the first hit and emits the tail, the doubled
/// one replaces every match and never re-scans a replacement
/// (bash `v=aaa; ${v//aa/b}` → `ba`, `${v//a/aa}` → `aabc`).
#[test]
fn the_walk_replaces_and_resumes() {
    assert_eq!(sub(b"abc", b"a", b"X", false), "Xbc");
    assert_eq!(sub(b"aaa", b"a", b"X", true), "XXX");
    assert_eq!(sub(b"aaa", b"aa", b"b", true), "ba");
    assert_eq!(sub(b"aaaa", b"aa", b"b", true), "bb");
    assert_eq!(sub(b"abc", b"a", b"aa", true), "aabc");
    // An empty pattern matches nothing, and an empty replacement deletes.
    assert_eq!(sub(b"abc", b"", b"X", true), "abc");
    assert_eq!(sub(b"abc", b"a", b"", true), "bc");
    // No match leaves the value whole.
    assert_eq!(sub(b"abc", b"z", b"X", true), "abc");
    // The longest match at the leftmost start.
    assert_eq!(sub(b"abc", b"a*", b"X", false), "X");
    assert_eq!(sub(b"abc", b"*b", b"X", false), "Xc");
}

/// Every `&` byte of the **expanded** replacement is the matched text, and each
/// match gets its own (bash `v=abc; ${v/a/X&Y}` → `XaYbc`,
/// `${v//a/X&Y&}` → `XaYaXaYa`).
#[test]
fn the_ampersand_is_the_matched_text() {
    assert_eq!(sub(b"abc", b"a", b"X&Y", false), "XaYbc");
    assert_eq!(sub(b"abc", b"a", b"X&Y&", false), "XaYabc");
    assert_eq!(sub(b"aaa", b"a", b"X&Y&", true), "XaYaXaYaXaYa");
    assert_eq!(sub(b"abc", b"a", b"&", false), "abc");
}

/// `splice` writes the replacement with every unquoted `&` replaced by the
/// matched text and every other byte copied; an empty mask reads unquoted past
/// the end, the defensive padding rule.
#[test]
fn splice_copies_and_substitutes() {
    let mut out: Vec<u8> = Vec::new();
    splice(&mut out, b"X&Y", &[], b"a");
    assert_eq!(out, b"XaY");
    out.clear();
    splice(&mut out, b"", &[], b"a");
    assert!(out.is_empty());
    out.clear();
    splice(&mut out, b"&&", &[], b"ab");
    assert_eq!(out, vec![b'a', b'b', b'a', b'b']);
}

/// The `&`'s own bit decides: a quoted bit emits the literal `&`, an unquoted
/// one the matched text (bash `${v/a/X'&'Y}` → `X&Ybc`, `${v/a/X&Y}` →
/// `XaYbc`); the bits are read at the byte's own index, and a mask shorter
/// than the text pads unquoted.
#[test]
fn the_ampersand_bit_gates_the_splice() {
    // The mask is parallel to the replacement: index 1 is unquoted, index 3
    // quoted.
    let mask = [
        MaskBit::Unquoted,
        MaskBit::Unquoted,
        MaskBit::Unquoted,
        MaskBit::Quoted,
    ];
    let mut out: Vec<u8> = Vec::new();
    splice(&mut out, b"X&Y&Z", &mask, b"a");
    assert_eq!(out, b"XaY&Z");
}
