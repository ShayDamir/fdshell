//! Rendering: an `ArgKind` against a fragment, flag spellings, and
//! the `--long=` prefix for inline values. `Values` rides the
//! matching/ranking core like every other provider; `File` delegates
//! to the file provider.

use alloc::vec::Vec;

use super::super::Provider;
use super::super::budget::{MAX_CANDIDATES, truncate_to};
use super::super::rank::{Candidate, Signals, rank};
use builtins::spec::{ArgKind, Flag, Spec};

pub(crate) fn from_kind(
    kind: ArgKind,
    fragment: &[u8],
    files: &dyn Provider,
    buffer: &[u8],
    cursor: usize,
) -> Vec<Vec<u8>> {
    match kind {
        ArgKind::Values(values) => values_answer(values, fragment),
        ArgKind::Free => Vec::new(),
        ArgKind::File => files.candidates(buffer, cursor, fragment),
    }
}

fn values_answer(values: &[&[u8]], fragment: &[u8]) -> Vec<Vec<u8>> {
    let candidates: Vec<Candidate> = values
        .iter()
        .map(|bytes| Candidate {
            bytes,
            signals: Signals::default(),
        })
        .collect();
    let mut out: Vec<Vec<u8>> = rank(fragment, &candidates)
        .iter()
        .map(|bytes| {
            let mut rendered = bytes.to_vec();
            rendered.push(b' ');
            rendered
        })
        .collect();
    truncate_to(&mut out, MAX_CANDIDATES);
    out
}

/// Flag spellings ranked against `word`, skipping `single_use` flags
/// already in `seen`.
pub(crate) fn flag_names(spec: &Spec, seen: &[&Flag], word: &[u8]) -> Vec<Vec<u8>> {
    let spellings = spellings(spec, seen);
    let candidates: Vec<Candidate> = spellings
        .iter()
        .map(|bytes| Candidate {
            bytes: bytes.as_slice(),
            signals: Signals::default(),
        })
        .collect();
    let mut out: Vec<Vec<u8>> = rank(word, &candidates)
        .iter()
        .map(|bytes| {
            let mut rendered = bytes.to_vec();
            rendered.push(b' ');
            rendered
        })
        .collect();
    truncate_to(&mut out, MAX_CANDIDATES);
    out
}

fn spellings(spec: &Spec, seen: &[&Flag]) -> Vec<Vec<u8>> {
    let mut out: Vec<Vec<u8>> = Vec::new();
    for flag in spec.flags {
        if flag.single_use && seen.contains(&flag) {
            continue;
        }
        if let Some(short) = flag.short {
            out.push(alloc::vec![b'-', short]);
        }
        if let Some(long) = flag.long {
            out.push(long.to_vec());
        }
    }
    out
}

/// Prepend `--long=` (the `key` as typed) to each candidate.
pub(crate) fn inline(key: &[u8], candidates: Vec<Vec<u8>>) -> Vec<Vec<u8>> {
    let mut prefix = Vec::new();
    prefix.extend_from_slice(key);
    prefix.push(b'=');
    candidates
        .into_iter()
        .map(|mut candidate| {
            let mut rendered = prefix.clone();
            rendered.append(&mut candidate);
            rendered
        })
        .collect()
}

#[cfg(test)]
mod tests;
