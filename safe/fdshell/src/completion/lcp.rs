//! The longest common prefix of a candidate set: the first Tab's
//! insertion source. Byte-wise and case-sensitive — a case-folded match
//! set may have a byte-LCP of `&[]`, and inserting a prefix whose bytes
//! differ from the typed word would corrupt the buffer. Append
//! characters stay provider-side (see `decide`); this module defines
//! only the helper and the extends-word predicate.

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

#[cfg(test)]
mod tests;
