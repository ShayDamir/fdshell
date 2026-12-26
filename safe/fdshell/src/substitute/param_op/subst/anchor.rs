//! The anchored substitution forms `${name/#pat/rep}` and `${name/%pat/rep}`
//! (bash 5.2+, task #746): the replacement takes the **first** match of the
//! pattern anchored at the value's **start** (`#`) or **end** (`%`), measured on
//! bash 5.3.20 (`${v/#a/X}` → `Xbc`, `${v/%c/X}` → `abX`). The walk is
//! therefore **not** [`super::replace::substitute`]'s leftmost-then-longest one:
//! `#` matches only at `start == 0` with the longest match there, `%` only at the
//! **earliest** start whose whole tail matches.
//!
//! An empty pattern **inserts** at the anchor (`${v/#/X}` → `Xabc`, `${v/%/X}` →
//! `abcX`, and `&` splices as the empty match, `${v/#/X&Y}` → `XYabc`) — the
//! unanchored family has no such rule, where the `k > 0` floor of
//! [`super::replace::match_len`] is what keeps its walk alive. A pattern that
//! does not match at the anchor keeps the value whole; there is no insertion.
//!
//! The anchor byte is **syntax** directly behind a single `/` and only where it
//! is unquoted, so [`super::super::scan::ops::doubled_op`] recognises it on the
//! operator scan through the region rule, before the word is processed
//! (LESSONS: "The anchored `${name/#pat/rep}` forms").

// mutants: -C --lib -C --test -C pattern_subst -- -E 'test(/^substitute::/) | binary(pattern_subst)'

use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use sys::ShortCStr;

use crate::error::resolve::ResolveError;
use crate::glob::{earliest_tail, literal};
use crate::mask::MaskBit;

use super::replace::{match_len, splice};

/// Where an anchored pattern must match, the byte that says so.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::substitute) enum Anchor {
    /// `#` — the pattern must match at the value's start.
    Prefix,
    /// `%` — the pattern must match the value's whole tail.
    Suffix,
}

/// The anchor behind a `/`: a raw, **unquoted** `#` or `%` and nothing else. The
/// byte is syntax, so it is recognised on the raw operator scan, before the word
/// expands — an unquoted variable holding the byte is pattern data
/// (`x=a; ${v/#$x/X}` anchors and replaces `a`) — while a quote region that
/// opened inside the braces keeps it word data (`${v/'#a'/X}`), and an enclosing
/// `"${…}"` region reads unquoted (the region rule of `scan.rs`).
pub(in crate::substitute) fn recognize(next: Option<u8>, quoted: bool) -> Option<Anchor> {
    if quoted {
        return None;
    }
    match next {
        Some(b'#') => Some(Anchor::Prefix),
        Some(b'%') => Some(Anchor::Suffix),
        _ => None,
    }
}

/// The anchored substitution: the match at the anchor replaced by `rep`, the
/// value whole when the pattern does not match there.
pub(super) fn apply(
    value: &[u8],
    pat: &[u8],
    pat_mask: &[MaskBit],
    rep: &[u8],
    rep_mask: &[MaskBit],
    anchor: Anchor,
) -> Result<ShortCStr, Report<ResolveError>> {
    let mut out: Vec<u8> = Vec::with_capacity(value.len());
    match span(value, pat, pat_mask, anchor) {
        Some((head, len)) => {
            out.extend_from_slice(value.get(..head).ok_or(ResolveError::Never)?);
            let matched = value.get(head..head + len).ok_or(ResolveError::Never)?;
            splice(&mut out, rep, rep_mask, matched);
            out.extend_from_slice(value.get(head + len..).ok_or(ResolveError::Never)?);
        }
        None => out.extend_from_slice(value),
    }
    ShortCStr::from_vec(out).change_context(ResolveError::Never)
}

/// Where the anchored match sits — how many value bytes stay in front of it and
/// how many are the match — `None` when the pattern does not match at the anchor.
/// An empty pattern inserts (`#` before the value, `%` after it), so `len` is 0
/// and `&` splices as the empty match. The suffix arm takes the earliest start
/// whose **whole** tail matches, which is the longest tail at that point.
fn span(value: &[u8], pat: &[u8], pat_mask: &[MaskBit], anchor: Anchor) -> Option<(usize, usize)> {
    if pat.is_empty() {
        return Some(match anchor {
            Anchor::Prefix => (0, 0),
            Anchor::Suffix => (value.len(), 0),
        });
    }
    match anchor {
        Anchor::Prefix => match_len(pat, pat_mask, value, 0).map(|len| (0, len)),
        Anchor::Suffix => {
            if let Some(lit) = literal(pat, pat_mask) {
                return value
                    .ends_with(&lit)
                    .then_some((value.len() - lit.len(), lit.len()));
            }
            earliest_tail(pat, pat_mask, value).map(|start| (start, value.len() - start))
        }
    }
}

#[cfg(test)]
mod tests;
