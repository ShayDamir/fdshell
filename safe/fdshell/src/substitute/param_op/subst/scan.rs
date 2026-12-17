//! The separator scan of a `${name/pat/rep}` body: the first `/` that is a
//! separator, found by the region rules the body scanner already uses
//! (`brace/scan.rs`'s doc, clauses 1–5), re-walked here with a depth counter
//! because `Quoter::paren_span`/`tick_span` copy into a body instead of
//! indexing. A `/` is **data** — not the separator — when it sits:
//!
//! 1. inside a quote region that opened **inside the braces** (clause 1, the
//!    shared [`Quoter::quoted`]): an enclosing `"${…}"` marks every byte, yet
//!    bash expands inside double quotes, so that region must not shield the
//!    scan;
//! 2. the second byte of an unquoted escape pair (LESSONS: "POSIX #4.1
//!    escapes: the pair must be skipped by every byte-level scanner, and
//!    folded at every word surface");
//! 3. inside a `$(`…`)`, a backtick span or a nested `${`…`}` (clauses 3–5).
//!
//! The deliberate asymmetry with the pattern bytes: the **separator** reads the
//! raw mask through `Quoter` (machinery sees inside the braces), while the
//! pattern side keeps `pattern_word`'s byte-level rule, where an enclosing
//! quote makes a pattern metacharacter literal
//! (`tests/pattern.rs::enclosing_quotes_make_pattern_bytes_literal`). One rule
//! per layer; neither reading is an oversight. [`effective`] is the same rule
//! as a mask: the replacement side's quote truth, which its `&` arm reads.

// mutants: -C --lib -C --test -C pattern_subst -- -E 'test(/^substitute::/) | binary(pattern_subst)'
use crate::mask::MaskBit;
use crate::substitute::brace::scan::span::Quoter;
use alloc::vec::Vec;

/// The byte offset of the body's separator `/` within `bytes`, `None` when the
/// body carries none — then the whole body is the pattern and the replacement
/// is empty. `body_start` is the word index of the first braced-content byte
/// and `start` the word index of `bytes[0]`; together they index `mask`.
pub(super) fn separator(
    bytes: &[u8],
    mask: &[MaskBit],
    body_start: usize,
    start: usize,
) -> Option<usize> {
    let q = Quoter::new(mask, body_start);
    let mut i = 0usize;
    while let Some(&b) = bytes.get(i) {
        if q.quoted(start + i) {
            i += 1;
            continue;
        }
        match b {
            b'/' => return Some(i),
            b'\\' => i += 2,
            b'`' => i = span(bytes, &q, start, i, None, b'`'),
            b'$' => match bytes.get(i + 1) {
                Some(b'(') => i = span(bytes, &q, start, i + 1, Some(b'('), b')'),
                Some(b'{') => i = span(bytes, &q, start, i + 1, Some(b'{'), b'}'),
                _ => i += 1,
            },
            _ => i += 1,
        }
    }
    None
}

/// The replacement side's **effective** mask: one bit per word byte, the
/// region-start rule ([`Quoter::quoted`]) applied to the raw mask — a byte is
/// quoted **iff** its region's `QuotedStart` lies inside the braces. The
/// enclosing `"${…}"` region reads unquoted, an inner `'&'`/`"&"` region
/// protects its bytes (task #745, `tests/pattern_subst.rs`).
pub(super) fn effective(mask: &[MaskBit], body_start: usize) -> Vec<MaskBit> {
    let q = Quoter::new(mask, body_start);
    (0..mask.len())
        .map(|i| MaskBit::from_quoted(q.quoted(i)))
        .collect()
}

/// The index just past the span opened by `open` at `open_at`: the closer that
/// brings the depth back to zero, escape pairs and quoted bytes skipped.
/// `open` is `None` for a backtick span, whose opener is its own closer.
fn span(
    bytes: &[u8],
    q: &Quoter<'_>,
    start: usize,
    open_at: usize,
    open: Option<u8>,
    close: u8,
) -> usize {
    let mut depth = 1usize;
    let mut i = open_at + 1;
    while let Some(&b) = bytes.get(i) {
        if !q.quoted(start + i) {
            if b == b'\\' {
                i += 2;
                continue;
            }
            depth += usize::from(open.is_some_and(|o| b == o));
            depth -= usize::from(b == close);
            if depth == 0 {
                return i + 1;
            }
        }
        i += 1;
    }
    i
}

#[cfg(test)]
mod tests;
