#![allow(clippy::unwrap_used)]

//! Pins for `classify`: each class, the tier precedence, ASCII-only
//! folding, exact-case witnesses, and the empty / over-long corners.

use super::{MatchClass, classify, is_exact_case};
use MatchClass::{Exact, Fuzzy, Prefix, Substring};

#[test]
fn exact_is_byte_equality() {
    assert_eq!(classify(b"git", b"git"), Some(Exact));
    assert_eq!(classify(b"", b""), Some(Exact));
}

#[test]
fn prefix_beats_substring_and_fuzzy() {
    assert_eq!(classify(b"gi", b"git"), Some(Prefix));
    assert_eq!(classify(b"GI", b"git"), Some(Prefix));
}

#[test]
fn substring_beats_fuzzy() {
    assert_eq!(classify(b"it", b"git"), Some(Substring));
    assert_eq!(classify(b"IT", b"git"), Some(Substring));
}

#[test]
fn fuzzy_is_a_subsequence() {
    assert_eq!(classify(b"gt", b"git"), Some(Fuzzy));
    assert_eq!(classify(b"ac", b"abc"), Some(Fuzzy));
    assert_eq!(classify(b"GT", b"git"), Some(Fuzzy));
}

#[test]
fn a_non_subsequence_is_no_match() {
    assert_eq!(classify(b"ca", b"abc"), None);
    assert_eq!(classify(b"zz", b"git"), None);
}

#[test]
fn case_folding_is_ascii_only() {
    // Case-folded exact matches; non-ASCII bytes compare byte-exact.
    assert_eq!(classify(b"GIT", b"git"), Some(Exact));
    assert_eq!(classify("\u{c9}".as_bytes(), "\u{e9}".as_bytes()), None);
    assert_eq!(
        classify("\u{e9}".as_bytes(), "\u{e9}".as_bytes()),
        Some(Exact)
    );
}

#[test]
fn exact_case_witness_per_tier() {
    assert!(is_exact_case(b"git", b"git"));
    assert!(!is_exact_case(b"GIT", b"git"));
    assert!(is_exact_case(b"gi", b"git"));
    assert!(!is_exact_case(b"GI", b"git"));
    assert!(is_exact_case(b"it", b"git"));
    assert!(!is_exact_case(b"IT", b"git"));
    assert!(is_exact_case(b"gt", b"git"));
    assert!(!is_exact_case(b"GT", b"git"));
}

#[test]
fn empty_word_matches_every_non_empty_candidate_as_prefix() {
    assert_eq!(classify(b"", b"git"), Some(Prefix));
}

#[test]
fn empty_candidate_against_a_word_is_no_match() {
    assert_eq!(classify(b"git", b""), None);
}

#[test]
fn a_word_longer_than_the_candidate_is_no_match() {
    assert_eq!(classify(b"gits", b"git"), None);
    assert_eq!(classify(b"gitsx", b"git"), None);
}
