// mutants: -C --lib -C --test -C glob -C --test -C case -C --test -C pattern -C --test -C pattern_subst -- -E 'test(/^glob::r#match::/) | binary(glob) | binary(case) | binary(pattern) | binary(pattern_subst)'
//! Single-pass completion sets for word patterns, replacing the
//! candidate-length retry loops of the parameter-expansion pattern family.
//!
//! [`completions`] answers, for every prefix length `k`, whether the whole
//! pattern matches `name[..k]`; [`tails`] answers the suffix mirror — for
//! every start `s`, whether the whole pattern matches `name[s..]`. Both are
//! one forward/backward DP over the token list (O(tokens × n), iterative —
//! LESSONS: "Recursive glob_match caused stack overflow on long inputs"),
//! so a shortest/longest question becomes a scan of one row instead of a
//! full match per candidate length. No `dotglob` rule: word patterns never
//! carry the `FNM_PERIOD` dot block.

#![allow(clippy::indexing_slicing)]

use alloc::vec;
use alloc::vec::Vec;

use crate::mask::MaskBit;

use super::token::{self, Token};

/// `result[k]` iff `pat` matches `name[..k]` in full, for every `k` in
/// `0..=name.len()`. `reach[j]` tracks whether the tokens consumed so far
/// can match `name[..j]`; a `Star` propagates reachability forward.
pub(crate) fn completions(pat: &[u8], mask: &[MaskBit], name: &[u8]) -> Vec<bool> {
    let tokens = token::tokenize(pat, mask);
    let mut reach = vec![false; name.len() + 1];
    reach[0] = true;
    for tok in tokens {
        let mut next = vec![false; name.len() + 1];
        match tok {
            Token::Star => {
                let mut seen = false;
                for j in 0..=name.len() {
                    seen |= reach[j];
                    next[j] = seen;
                }
            }
            _ => {
                for j in 0..name.len() {
                    if reach[j] && token::matches_byte(tok, pat, mask, name[j]) {
                        next[j + 1] = true;
                    }
                }
            }
        }
        reach = next;
    }
    reach
}

/// `result[s]` iff `pat` matches `name[s..]` in full, for every `s` in
/// `0..=name.len()`. Tokens run in reverse; `can[j]` tracks whether the
/// tokens already processed match `name[j..]`, and a `Star` extends
/// `can[j]` from `can[j + 1]` scanning descending.
pub(crate) fn tails(pat: &[u8], mask: &[MaskBit], name: &[u8]) -> Vec<bool> {
    let tokens = token::tokenize(pat, mask);
    let mut can = vec![false; name.len() + 1];
    can[name.len()] = true;
    for tok in tokens.into_iter().rev() {
        let mut next = vec![false; name.len() + 1];
        match tok {
            Token::Star => {
                for j in (0..=name.len()).rev() {
                    next[j] = can[j] || (j < name.len() && next[j + 1]);
                }
            }
            _ => {
                for j in 0..name.len() {
                    if can[j + 1] && token::matches_byte(tok, pat, mask, name[j]) {
                        next[j] = true;
                    }
                }
            }
        }
        can = next;
    }
    can
}

/// The smallest start in `0..name.len()` whose whole tail matches `pat`,
/// or `None`. The range excludes `name.len()` itself: a pattern matching
/// only the empty tail also matches at start `0` for a non-empty name, and
/// an empty name has no start at all.
pub(crate) fn earliest_tail(pat: &[u8], mask: &[MaskBit], name: &[u8]) -> Option<usize> {
    tails(pat, mask, name)
        .into_iter()
        .take(name.len())
        .position(|hit| hit)
}

#[cfg(test)]
mod tests;
