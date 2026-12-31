// mutants: --test-lib

//! The `$( … )`, `${ … }` and `` ` … ` `` region readers used by the
//! double-quote scanner (task #130).
//!
//! A nested region is scanned as one unit: its bytes go into the word with
//! quoted mask bits (the region is quoted material), `pos` advances by every raw
//! byte it consumed, and the enclosing quote stays open across it — an inner
//! `"` never closes the outer quoted region.

use core::cmp::Ordering;

use super::super::token::{HeredocMask, State};
use crate::error::parse::ParseError;
use crate::region_scan::{scan_backtick, scan_brace_spans};
use error_stack::Report;

/// Consume the region's raw bytes from the stream: the scanner worked on the
/// slice, so the stream is advanced by the bytes after the caller's byte
/// (`start` is that byte's index, and the token loop already consumed it).
fn take(bytes: &mut core::iter::Peekable<impl Iterator<Item = u8>>, consumed: usize) {
    for _ in 1..consumed {
        bytes.next();
    }
}

/// Read a `$( … )` region inside double quotes. Its body is kept verbatim
/// (quote bytes included) because `cmd_subst` re-parses it with its own
/// quote-aware scan, and it must close, exactly like the unquoted path.
pub(super) fn dollar_paren(
    st: &mut State,
    bytes: &mut core::iter::Peekable<impl Iterator<Item = u8>>,
    line: &[u8],
) -> Result<(), Report<ParseError>> {
    // The `$( … )` reader consumes the masked iterator only, so a
    // heredoc mask needs no thread-through here.
    st.read_dollar_paren(bytes, line, true)
}

/// Read a `${ … }` region inside double quotes. Its quotes are dropped: the
/// substitution pass takes the braced content verbatim, so a kept `"` would
/// print literally (`${u:-"z w"}` → `z w`, like bash). A quote pair that
/// contributes no byte records its zero-byte span (task #321's rule) at the
/// stripped body's offset — the outer tokenizer never sees a nested pair, so
/// the body scan reports it (task #571). The body is pushed segment-wise
/// over the inner quote pairs' ranges (task #796), so an inner `'&'` keeps
/// its region boundary in the mask instead of collapsing into the enclosing
/// region, and a `$'…'` pair decodes at push time (task #878), its leading
/// `$` dropped with its quote bytes. An unterminated region consumes what it
/// can and returns, leaving the enclosing quote open, so the parse reports
/// the real unbalanced quote.
pub(super) fn brace(
    st: &mut State,
    bytes: &mut core::iter::Peekable<impl Iterator<Item = u8>>,
    line: &[u8],
    mask: Option<&HeredocMask>,
) -> Result<(), Report<ParseError>> {
    let start = st.pos - 1;
    let mut scanned = scan_brace_spans(line, start);
    // The raw scan is exact while it stops before the first masked
    // byte; only a scan that reaches one re-runs over the masked
    // suffix, so the masked iterator and the raw scan agree. The
    // comparison is stated operator-free (`matches!` + `saturating_add`,
    // CATCHING_MUTANTS rule 30): the boundary answer has no probe that
    // separates it from either neighbour.
    if let Some(mask) = mask
        && let Some(next) = mask.next_masked(line, start)
        && matches!(next.cmp(&start.saturating_add(scanned.1)), Ordering::Less)
    {
        scanned = scan_brace_spans(&mask.masked_suffix(line, start), 0);
    }
    let (body, consumed, closed, spans, intervals, ansi_intervals) = scanned;
    take(bytes, consumed);
    // `consumed` starts at the `$`, which the token loop already counted.
    st.pos += consumed.saturating_sub(1);
    st.push_masked(b'$', true)?;
    st.push_masked(b'{', true)?;
    let base = st.cur.len();
    for &s in &st.push_masked_body(&body, &intervals, &ansi_intervals, &spans)? {
        st.spans.push(base + s);
    }
    if closed {
        // A body ending in an inner pair leaves the `}` as the enclosing
        // region resuming (task #796), so it reads unquoted to the body
        // scanner instead of as data of the inner region.
        if intervals.last().is_some_and(|&(_, end)| end == body.len()) {
            st.push_resume(b'}')?;
        } else {
            st.push_masked(b'}', true)?;
        }
    }
    Ok(())
}

/// Read a `` ` … ` `` region inside double quotes, terminated by the first
/// unescaped, unquoted backtick; its quotes are dropped like the `${ … }`
/// body. The region is one quoted unit, so the substitution pass expands it as
/// a backtick arm under an all-quoted mask — its output can never split.
pub(super) fn backtick(
    st: &mut State,
    bytes: &mut core::iter::Peekable<impl Iterator<Item = u8>>,
    line: &[u8],
    mask: Option<&HeredocMask>,
) -> Result<(), Report<ParseError>> {
    let start = st.pos - 1;
    let mut scanned = scan_backtick(line, start);
    // Operator-free for the same reason `brace` states it so
    // (CATCHING_MUTANTS rule 30).
    if let Some(mask) = mask
        && let Some(next) = mask.next_masked(line, start)
        && matches!(next.cmp(&start.saturating_add(scanned.1)), Ordering::Less)
    {
        scanned = scan_backtick(&mask.masked_suffix(line, start), 0);
    }
    let (body, consumed, closed) = scanned;
    take(bytes, consumed);
    // `consumed` starts at the backtick, which the token loop already counted.
    st.pos += consumed.saturating_sub(1);
    st.push_masked(b'`', true)?;
    st.push_masked_run(&body, true)?;
    if closed {
        st.push_masked(b'`', true)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
