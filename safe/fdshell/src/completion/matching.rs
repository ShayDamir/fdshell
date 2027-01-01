//! The match classes a candidate can fall into against the word, and the
//! classification itself. Pure byte work: ASCII-only case folding
//! (`eq_ignore_ascii_case`), so non-ASCII bytes compare byte-exact —
//! no Unicode case tables exist in this `no_std` crate.

/// How a candidate matches the word, best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MatchClass {
    Exact,
    Prefix,
    Substring,
    Fuzzy,
}

impl MatchClass {
    /// Sort key for ranking: lower is better. Explicit, so the tier order
    /// does not silently ride on the declaration order of the enum.
    pub(crate) fn tier(self) -> u8 {
        match self {
            Self::Exact => 0,
            Self::Prefix => 1,
            Self::Substring => 2,
            Self::Fuzzy => 3,
        }
    }
}

/// Classify `candidate` against `word`, case-insensitively (ASCII only).
/// `None` when no class fits.
pub(crate) fn classify(word: &[u8], candidate: &[u8]) -> Option<MatchClass> {
    classify_impl(word, candidate, true)
}

/// Whether a case-sensitive witness exists for the same tier: `classify`
/// with no folding. Ranking uses this to put exact-case matches first.
pub(crate) fn is_exact_case(word: &[u8], candidate: &[u8]) -> bool {
    classify_impl(word, candidate, false).is_some()
}

/// First hit wins, in tier order: a prefix is also a substring and every
/// prefix/substring is a subsequence, so `Fuzzy` checked first would
/// collapse all tiers.
fn classify_impl(word: &[u8], candidate: &[u8], fold: bool) -> Option<MatchClass> {
    if equal(word, candidate, fold) {
        Some(MatchClass::Exact)
    } else if prefix(word, candidate, fold) {
        Some(MatchClass::Prefix)
    } else if substring(word, candidate, fold) {
        Some(MatchClass::Substring)
    } else if subsequence(word, candidate, fold) {
        Some(MatchClass::Fuzzy)
    } else {
        None
    }
}

fn same(a: u8, b: u8, fold: bool) -> bool {
    if fold {
        a.eq_ignore_ascii_case(&b)
    } else {
        a == b
    }
}

fn equal(word: &[u8], candidate: &[u8], fold: bool) -> bool {
    word.len() == candidate.len()
        && word
            .iter()
            .zip(candidate.iter())
            .all(|(&a, &b)| same(a, b, fold))
}

fn prefix(word: &[u8], candidate: &[u8], fold: bool) -> bool {
    word.len() <= candidate.len()
        && word
            .iter()
            .zip(candidate.iter())
            .all(|(&a, &b)| same(a, b, fold))
}

fn substring(word: &[u8], candidate: &[u8], fold: bool) -> bool {
    // Reached only after `prefix` failed, so `word` is non-empty here:
    // an empty word is a prefix of every candidate.
    candidate
        .windows(word.len())
        .any(|window| equal(word, window, fold))
}

fn subsequence(word: &[u8], candidate: &[u8], fold: bool) -> bool {
    let mut remaining = word.iter().peekable();
    for &byte in candidate {
        if remaining.peek().is_some_and(|&&w| same(w, byte, fold)) {
            remaining.next();
        }
    }
    remaining.next().is_none()
}

#[cfg(test)]
mod tests;
