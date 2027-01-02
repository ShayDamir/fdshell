#![allow(clippy::unwrap_used)]

//! Pins for `longest_common_prefix` and `extends_word`.

use alloc::vec::Vec;

use super::{extends_word, insert_if_extends, longest_common_prefix};

#[test]
fn empty_set_has_no_prefix() {
    assert_eq!(longest_common_prefix(&[]), b"");
}

#[test]
fn single_candidate_is_its_own_prefix() {
    assert_eq!(longest_common_prefix(&[b"git"]), b"git");
    assert_eq!(longest_common_prefix(&[&b""[..]]), b"");
}

#[test]
fn no_common_prefix_is_empty() {
    assert_eq!(longest_common_prefix(&[b"git", b"low"]), b"");
    assert_eq!(longest_common_prefix(&[b"Alpha", b"alpha"]), b"");
}

#[test]
fn proper_prefix_set_yields_the_shortest_member() {
    assert_eq!(longest_common_prefix(&[b"git", b"gits", b"gitx"]), b"git");
}

#[test]
fn common_prefix_of_three_or_more() {
    assert_eq!(longest_common_prefix(&[b"gist", b"git", b"gizmo"]), b"gi");
}

#[test]
fn extends_word_only_when_strictly_longer_and_prefixed() {
    assert!(extends_word(b"gi", b"git"));
    assert!(!extends_word(b"git", b"git"));
    assert!(!extends_word(b"git", b"gi"));
    assert!(!extends_word(b"gi", b"glow"));
    assert!(extends_word(b"", b"git"));
}

fn set(items: &[&[u8]]) -> Vec<Vec<u8>> {
    items.iter().map(|item| item.to_vec()).collect()
}

#[test]
fn insert_if_extends_inserts_the_shared_prefix() {
    // The append characters are part of the rendered answers, so the
    // shared prefix of `alpha ` and `alpine ` is `alp`, not `alpha `.
    assert_eq!(
        insert_if_extends(&set(&[b"alpha ", b"alpine "]), b"al"),
        Some(b"alp".to_vec())
    );
    assert_eq!(
        insert_if_extends(&set(&[b"alpha ", b"alpine "]), b""),
        Some(b"alp".to_vec())
    );
}

#[test]
fn insert_if_extends_answers_nothing_when_the_prefix_adds_no_byte() {
    // LCP equal to the word, LCP shorter than the word, and a single
    // candidate that is exactly the word: nothing to insert.
    assert_eq!(insert_if_extends(&set(&[b"git", b"gits"]), b"git"), None);
    assert_eq!(insert_if_extends(&set(&[b"git"]), b"git"), None);
    assert_eq!(
        insert_if_extends(&set(&[b"alpha", b"alpine"]), b"alpine"),
        None
    );
}

#[test]
fn insert_if_extends_answers_nothing_for_a_case_folded_set_or_empty_set() {
    // A case-folded match set has a byte-LCP of `&[]`; inserting it
    // would corrupt the buffer, so the arm stays silent.
    assert_eq!(insert_if_extends(&set(&[b"Alpha", b"alpha"]), b"a"), None);
    assert_eq!(insert_if_extends(&set(&[b"Alpha", b"alpha"]), b""), None);
    assert_eq!(insert_if_extends(&[], b"git"), None);
}

#[test]
fn insert_if_extends_inserts_for_a_single_candidate_extending_the_word() {
    // `decide` never calls this with one candidate (its own arm handles
    // that), but the helper itself is total: a single candidate strictly
    // longer than the word extends it.
    assert_eq!(
        insert_if_extends(&set(&[b"alpha "]), b"al"),
        Some(b"alpha ".to_vec())
    );
}
