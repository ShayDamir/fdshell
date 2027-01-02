//! The longest common prefix of a candidate set: the first Tab's
//! insertion source. Byte-wise and case-sensitive — a case-folded match
//! set may have a byte-LCP of `&[]`, and inserting a prefix whose bytes
//! differ from the typed word would corrupt the buffer. Append
//! characters stay provider-side (see `decide`); this module defines
//! only the helper and the extends-word predicate.

use alloc::vec::Vec;

/// The byte-wise common prefix of the whole set, borrowed from the
/// first candidate. Empty set → `&[]`; a single candidate → itself.
pub(crate) fn longest_common_prefix<'a>(candidates: &[&'a [u8]]) -> &'a [u8] {
    let Some(first) = candidates.first() else {
        return &[];
    };
    let mut len = first.len();
    for other in candidates.iter().skip(1) {
        let common = first
            .iter()
            .zip(other.iter())
            .take_while(|(a, b)| a == b)
            .count();
        len = len.min(common);
    }
    first.split_at(len).0
}

/// Whether `prefix` strictly extends `word` by bytes. The predicate the
/// first-Tab arm uses to decide whether the LCP actually adds anything.
pub(crate) fn extends_word(word: &[u8], prefix: &[u8]) -> bool {
    prefix.len() > word.len() && prefix.starts_with(word)
}

/// The first Tab's insertion for a multi-candidate answer: the set's
/// longest common prefix, when it strictly extends `word` — `None` when
/// the prefix adds nothing (including an empty or single-equal set), so
/// `decide` keeps its measured no-op. The prefix is taken over the
/// rendered answers, trailing append characters included; that is safe
/// because a shared append byte only ever lengthens a prefix the set
/// already shares.
pub(crate) fn insert_if_extends(candidates: &[Vec<u8>], word: &[u8]) -> Option<Vec<u8>> {
    let refs: Vec<&[u8]> = candidates.iter().map(Vec::as_slice).collect();
    let prefix = longest_common_prefix(&refs);
    extends_word(word, prefix).then(|| prefix.to_vec())
}

#[cfg(test)]
mod tests;
