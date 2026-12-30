// mutants: --include-test fdshell --include-test brace_expand
//! The comma-amble splitting and the cartesian product (ports of bash's
//! `expand_amble` and `array_concat`).

use super::super::gobbler::gobble;
use super::super::seq::MAX_WORDS;
use crate::error::parse::ParseError;
use alloc::vec::Vec;
use error_stack::{Report, bail};

/// Split the amble on top-level commas and expand each element recursively,
/// concatenating the results (bash's `expand_amble`).
pub(super) fn expand_amble(amble: &[u8], depth: u32) -> Result<Vec<Vec<u8>>, Report<ParseError>> {
    let mut out: Vec<Vec<u8>> = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    while i <= amble.len() {
        let (ci, found, _) = gobble(amble, i, b',');
        let element = amble.get(start..ci).ok_or(ParseError::Never)?;
        match super::expand_word(element, depth)? {
            Some(words) => out.extend(words),
            None => out.push(element.to_vec()),
        }
        if !found {
            break;
        }
        i = ci + 1;
        start = i;
    }
    Ok(out)
}

/// The output word count of a cartesian product, enforcing the [MAX_WORDS]
/// cap. `Err` when the product overflows `usize` or exceeds the cap.
pub fn cross_total(left: usize, right: usize) -> Result<usize, Report<ParseError>> {
    let Some(total) = left.checked_mul(right) else {
        bail!(ParseError::BraceExpansionTooManyWords);
    };
    if total > MAX_WORDS {
        bail!(ParseError::BraceExpansionTooManyWords);
    }
    Ok(total)
}

/// Prepend the borrowed `single` to every word of `right` — `cross` with a
/// one-word left side. An empty `single` is the identity, as in [`cross`];
/// bails when the result would exceed [MAX_WORDS].
pub fn cross_left(
    single: &[u8],
    right: Vec<Vec<u8>>,
) -> Result<Vec<Vec<u8>>, Report<ParseError>> {
    if single.is_empty() {
        return Ok(right);
    }
    let total = cross_total(1, right.len())?;
    let mut out: Vec<Vec<u8>> = Vec::with_capacity(total);
    for word in right {
        let mut w: Vec<u8> = Vec::with_capacity(single.len() + word.len());
        w.extend_from_slice(single);
        w.extend_from_slice(&word);
        out.push(w);
    }
    Ok(out)
}

/// Append the borrowed `single` to every word of `left` — `cross` with a
/// one-word right side. An empty `single` is the identity, as in [`cross`];
/// bails when the result would exceed [MAX_WORDS].
pub fn cross_right(
    left: Vec<Vec<u8>>,
    single: &[u8],
) -> Result<Vec<Vec<u8>>, Report<ParseError>> {
    if single.is_empty() {
        return Ok(left);
    }
    let total = cross_total(left.len(), 1)?;
    let mut out: Vec<Vec<u8>> = Vec::with_capacity(total);
    for word in left {
        let mut w: Vec<u8> = Vec::with_capacity(word.len() + single.len());
        w.extend_from_slice(&word);
        w.extend_from_slice(single);
        out.push(w);
    }
    Ok(out)
}

/// The one-word product of two borrowed words — `cross` with both sides a
/// single borrowed word. One word can never exceed [MAX_WORDS].
pub fn cross_pair(left: &[u8], right: &[u8]) -> Vec<Vec<u8>> {
    let mut word: Vec<u8> = Vec::with_capacity(left.len() + right.len());
    word.extend_from_slice(left);
    word.extend_from_slice(right);
    alloc::vec![word]
}

/// Cartesian product (bash's `array_concat`); a single empty word is the
/// identity. Bails when the result would exceed [MAX_WORDS].
pub fn cross(left: Vec<Vec<u8>>, right: Vec<Vec<u8>>) -> Result<Vec<Vec<u8>>, Report<ParseError>> {
    if left.len() == 1 && left.first().is_some_and(|w| w.is_empty()) {
        return Ok(right);
    }
    if right.len() == 1 && right.first().is_some_and(|w| w.is_empty()) {
        return Ok(left);
    }
    let total = cross_total(left.len(), right.len())?;
    let mut out: Vec<Vec<u8>> = Vec::with_capacity(total);
    for l in &left {
        for r in &right {
            let mut w: Vec<u8> = Vec::with_capacity(l.len() + r.len());
            w.extend_from_slice(l);
            w.extend_from_slice(r);
            out.push(w);
        }
    }
    Ok(out)
}
