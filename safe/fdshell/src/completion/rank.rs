//! Dedup and ranking of candidates against the word. Pure: signals are
//! caller-supplied, never read here.
//!
//! Signal contract: `frequency` is an occurrence count, higher first;
//! `recency` is a caller-supplied monotonic tick where **larger = more
//! recent** (e.g. a history index counting up from the oldest entry).
//! `Signals::default()` (both 0) means "no signal", so non-history
//! providers get tier / exact-case / stable order alone.

use alloc::vec::Vec;

use super::matching::{MatchClass, classify, is_exact_case};

/// Caller-supplied usage signals; see the module docs for the contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Signals {
    pub(crate) frequency: usize,
    pub(crate) recency: u64,
}

/// One candidate with its signals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Candidate<'a> {
    pub(crate) bytes: &'a [u8],
    pub(crate) signals: Signals,
}

/// Drop byte-identical duplicates, preserving first occurrence.
pub(crate) fn dedup<'a>(candidates: &[&'a [u8]]) -> Vec<&'a [u8]> {
    let mut out: Vec<&[u8]> = Vec::new();
    for &candidate in candidates {
        if !out.contains(&candidate) {
            out.push(candidate);
        }
    }
    out
}

/// Non-matching candidates are dropped; byte-identical survivors keep
/// their first occurrence (signals included). Then a stable sort by
/// tier, exact-case first, frequency descending, recency descending —
/// full ties keep input order.
pub(crate) fn rank<'a>(word: &[u8], candidates: &[Candidate<'a>]) -> Vec<&'a [u8]> {
    let mut ranked: Vec<Ranked<'a>> = Vec::new();
    for candidate in candidates {
        if let Some(class) = classify(word, candidate.bytes)
            && !ranked
                .iter()
                .any(|r: &Ranked<'_>| r.bytes == candidate.bytes)
        {
            ranked.push(Ranked {
                bytes: candidate.bytes,
                class,
                exact_case: is_exact_case(word, candidate.bytes),
                signals: candidate.signals,
            });
        }
    }
    ranked.sort_by(|a, b| {
        a.class
            .tier()
            .cmp(&b.class.tier())
            .then_with(|| b.exact_case.cmp(&a.exact_case))
            .then_with(|| b.signals.frequency.cmp(&a.signals.frequency))
            .then_with(|| b.signals.recency.cmp(&a.signals.recency))
    });
    ranked.into_iter().map(|r| r.bytes).collect()
}

struct Ranked<'a> {
    bytes: &'a [u8],
    class: MatchClass,
    exact_case: bool,
    signals: Signals,
}

#[cfg(test)]
mod tests;
