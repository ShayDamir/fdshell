#![allow(clippy::unwrap_used)]

//! Pins for `longest_common_prefix` and `extends_word`.

use super::{extends_word, longest_common_prefix};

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
