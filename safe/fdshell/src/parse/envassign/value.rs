// mutants: --include-test fdshell --include-test env_assign
//! The value half of a `NAME=value` word: the parsed `Assign`, and the one
//! place its mask and spans are sliced at the `=` (tasks #217, #321).

use crate::mask::MaskBit;
use alloc::vec::Vec;
use sys::ShortCStr;

/// One raw `NAME=value` word: the name, the raw (unexpanded) value word, and
/// the value's per-byte quote mask — the token's word mask sliced at the `=`.
/// The mask travels with the value so every substitution site expands the value
/// as its own quoting says (task #217), never with an empty mask. `spans` is
/// the parallel zero-byte quote-span list, sliced at the same offset (task #321).
#[cfg_attr(test, derive(Debug, PartialEq))]
#[derive(Clone)]
pub struct Assign {
    pub name: ShortCStr,
    pub value: ShortCStr,
    pub mask: Vec<MaskBit>,
    pub spans: Vec<usize>,
}

/// The value's mask: the word mask sliced at the `=` (offset `name.len() + 1`).
/// This is the **only** place that offset exists, so the three assignment
/// surfaces cannot drift apart (LESSONS: slice the word, its mask and its
/// quoted flags with the same offset). A mask shorter than the value degrades
/// to unquoted, the same padding `substitute/arg.rs` applies.
pub fn value_mask(word_mask: &[MaskBit], name_len: usize) -> Vec<MaskBit> {
    word_mask.get(name_len + 1..).unwrap_or_default().to_vec()
}

/// The value's zero-byte quote spans (task #321): sliced at the same
/// `name.len() + 1` offset as [`value_mask`] and shifted down to value indices,
/// so the tilde gate reads the value's own coordinates.
pub fn value_spans(word_spans: &[usize], name_len: usize) -> Vec<usize> {
    let off = name_len + 1;
    word_spans
        .iter()
        .filter(|&&i| i >= off)
        .map(|&i| i - off)
        .collect()
}

/// The name's mask: the word mask's own prefix (offset 0), the slice
/// [`value_mask`] takes for the value — the name is expanded with the quoting
/// it was written with (task #632 R3, the `local` rule extended to `export`).
pub fn name_mask(word_mask: &[MaskBit], name_len: usize) -> &[MaskBit] {
    word_mask.get(..name_len).unwrap_or_default()
}

/// A valid assignment name: `[A-Za-z_][A-Za-z0-9_]*` with an optional
/// trailing `+` (append, handled downstream) or a `[...]` subscript suffix
/// (`a[1]=x`, whose inner is [`split_index_ref`]'s to judge). A lhs like
/// `${u` — the `${u=hello}` word-0 shape (task #905) — or `1X` is no name,
/// so the word stays a command word and expands through the ordinary word
/// pipeline. The rule [`assign_of`](super::assign_of) applies, subsuming
/// the old `%`-prefix, backslash and empty-lhs guards; the loose shape
/// test [`is_env_assign`](super::is_env_assign) stays separate for the
/// array opener, which validates names on its own door.
pub fn valid_name(lhs: &ShortCStr) -> bool {
    let bytes = lhs.as_bytes().unwrap_or(&[]);
    let head = match bytes.iter().position(|&b| b == b'[') {
        Some(open) if bytes.last() == Some(&b']') => bytes.get(..open),
        None => Some(bytes.strip_suffix(b"+").unwrap_or(bytes)),
        _ => None,
    };
    let Some(head) = head else {
        return false;
    };
    let Some((first, rest)) = head.split_first() else {
        return false;
    };
    (first.is_ascii_alphabetic() || *first == b'_')
        && rest.iter().all(|&b| b.is_ascii_alphanumeric() || b == b'_')
}

/// The name's zero-byte quote spans (task #321): the ones inside the name's own
/// bytes, unshifted — the name starts at index 0, so no offset applies.
pub fn name_spans(word_spans: &[usize], name_len: usize) -> Vec<usize> {
    word_spans
        .iter()
        .copied()
        .filter(|&i| i < name_len)
        .collect()
}
