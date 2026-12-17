#![allow(clippy::unwrap_used)]

//! Helper-level pins for the case-modification arm: the flip logic, the
//! per-byte pattern gate, and the scan split of the case operators. Each row
//! feeds the helper the text the program hands it and asserts the helper's
//! **own** answer (the bash value is in the row comment; the program-level rows
//! live in `tests/case_modify.rs`).

use alloc::vec::Vec;
use core::ffi::CStr;
use sys::ShortCStr;

use crate::substitute::param_op::{CaseKind, ParamOp, split_operator};

use super::{flip, matches};
use CaseKind::{Lower, Toggle, Upper};

/// `split_operator` on a braced body, as bytes (the scan is positional).
fn scan(body: &'static CStr) -> Option<(Vec<u8>, CaseKind, Vec<u8>)> {
    let (name, op, word) = split_operator(&ShortCStr::from(body), &[], 0)?;
    let kind = match op {
        ParamOp::Case(kind) => kind,
        _ => panic!("expected a case operator for {body:?}, got {op:?}"),
    };
    Some((
        name.as_bytes().unwrap().to_vec(),
        kind,
        word.as_bytes().unwrap().to_vec(),
    ))
}

fn b(s: &'static CStr) -> Vec<u8> {
    ShortCStr::from(s).as_bytes().unwrap().to_vec()
}

/// The flip maps ASCII case and passes every other byte through — bytes, not
/// characters (the substring arm's precedent). Upper and lower move the letter,
/// toggle swaps it, and a digit or punctuation is unchanged under all three.
#[test]
fn flip_maps_ascii_case_and_passes_other_bytes() {
    assert_eq!(flip(Upper(false), b'a'), b'A'); // ${x^} on `a` -> A
    assert_eq!(flip(Upper(true), b'Z'), b'Z'); // already upper
    assert_eq!(flip(Upper(false), b'1'), b'1');
    assert_eq!(flip(Upper(false), b'-'), b'-');
    assert_eq!(flip(Lower(false), b'A'), b'a'); // ${x,} on `A` -> a
    assert_eq!(flip(Lower(true), b'z'), b'z'); // already lower
    assert_eq!(flip(Lower(false), b'9'), b'9');
    assert_eq!(flip(Toggle(false), b'a'), b'A'); // ${x~} on `a` -> A
    assert_eq!(flip(Toggle(false), b'A'), b'a'); // ${x~} on `A` -> a
    assert_eq!(flip(Toggle(true), b'q'), b'Q');
    assert_eq!(flip(Toggle(true), b'Q'), b'q');
    assert_eq!(flip(Toggle(true), b'_'), b'_');
}

/// The spelling decides the byte width and the every-byte scope: the single
/// spellings are one byte wide and act on one byte, the doubled ones two bytes
/// wide and act on every byte. The arm's `word_offset` reads this, never the
/// `_ => 2` fallback.
#[test]
fn the_spelling_sets_the_width_and_scope() {
    assert_eq!(Upper(false).word_offset(), 1);
    assert_eq!(Upper(true).word_offset(), 2);
    assert_eq!(Lower(false).word_offset(), 1);
    assert_eq!(Lower(true).word_offset(), 2);
    assert_eq!(Toggle(false).word_offset(), 1);
    assert_eq!(Toggle(true).word_offset(), 2);
    assert!(!Upper(false).double());
    assert!(Upper(true).double());
    assert!(!Lower(false).double());
    assert!(Lower(true).double());
    assert!(!Toggle(false).double());
    assert!(Toggle(true).double());
}

/// An omitted or empty pattern is `?`, which matches every byte, so the
/// patternless spelling flips too — one code path, no special case.
#[test]
fn an_empty_pattern_matches_every_byte() {
    assert!(matches(b"", &[], b'a'));
    assert!(matches(b"", &[], b'.'));
    assert!(matches(b"", &[], b'1'));
}

/// A present pattern is matched byte-by-byte with the pattern family's matcher:
/// `?` and `*` match any single byte, a literal byte matches only itself.
#[test]
fn a_present_pattern_matches_byte_by_byte() {
    assert!(matches(b"?", &[], b'a')); // ${x^?} flips the first byte
    assert!(matches(b"*", &[], b'q')); // ${x^*} flips the first byte
    assert!(matches(b"a", &[], b'a')); // ${x^a} on `a` flips it
    assert!(!matches(b"a", &[], b'b')); // ${x^a} on `b` leaves it
    assert!(!matches(b"d", &[], b'a')); // ${x^d} on `a` leaves it
}

/// The case operators split the body into name, kind and word, both spellings,
/// exactly as the word-carrying and pattern families do (bash reads `${x^}` as
/// the name `x` with the upper arm). The operator byte at the body end is an
/// operator with the empty word.
#[test]
fn case_operators_split_the_body_both_spellings() {
    assert_eq!(scan(c"x^"), Some((b(c"x"), Upper(false), b(c""))));
    assert_eq!(scan(c"x^^"), Some((b(c"x"), Upper(true), b(c""))));
    assert_eq!(scan(c"x,"), Some((b(c"x"), Lower(false), b(c""))));
    assert_eq!(scan(c"x,,"), Some((b(c"x"), Lower(true), b(c""))));
    assert_eq!(scan(c"x~"), Some((b(c"x"), Toggle(false), b(c""))));
    assert_eq!(scan(c"x~~"), Some((b(c"x"), Toggle(true), b(c""))));
    // The pattern argument behind the operator is the word.
    assert_eq!(scan(c"x^a"), Some((b(c"x"), Upper(false), b(c"a"))));
    assert_eq!(scan(c"x^^a"), Some((b(c"x"), Upper(true), b(c"a"))));
    assert_eq!(scan(c"x~D"), Some((b(c"x"), Toggle(false), b(c"D"))));
    // A case byte at index 0 opens nothing (the name-in-front rule), so the
    // content stays a name — `${^x}` reads as the name `^x` (bash rejects it).
    assert_eq!(scan(c"^x"), None);
    assert_eq!(scan(c",x"), None);
    assert_eq!(scan(c"~x"), None);
}

/// A subscript's bytes belong to the name, so the case operator fires on the
/// byte after the matching `]`: `${a[0]^}` is the name `a[0]` with the upper arm.
#[test]
fn a_case_operator_after_a_subscript_keeps_the_name() {
    assert_eq!(scan(c"a[0]^"), Some((b(c"a[0]"), Upper(false), b(c""))));
    assert_eq!(scan(c"a[0]^^"), Some((b(c"a[0]"), Upper(true), b(c""))));
    assert_eq!(scan(c"ab[c]~"), Some((b(c"ab[c]"), Toggle(false), b(c""))));
}
