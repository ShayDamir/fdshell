// mutants: -C --lib -- -E 'test(/^scan::/)'

use crate::bytes::{SQUOTE, escape_applies};
use crate::region_scan::scan_brace_at;
use crate::scan::ScanState;

/// Fold one byte of an open `'…'` span into the scan state and return the next
/// position to scan. Every byte of a span is word content: no separator,
/// comment, operator or quote toggle is recognized inside it, and the span ends
/// at its closing `'`.
///
/// A plain span has no escape pair at all (POSIX §2.2.3 — a backslash in it is
/// literal, so `echo 'a\'` keeps it), and only the ANSI-C kind decodes escapes:
/// inside a `$'…'` span the pair `\X` is consumed together, so an escaped `'`
/// never closes the span and a `;`/`|`/`#`/`)` written behind `\'` is still span
/// data — the shared rule is [`escape_applies`] (task #156).
pub(super) fn advance_single(state: &mut ScanState, line: &[u8], i: usize) -> usize {
    let b = line.get(i).copied().unwrap_or(0);
    state.word_active = true;
    if escape_applies(true, state.ansi_single, b) {
        // The pair is consumed together, and a trailing `\` at end of line
        // clamps to `line.len()` so the caller's end-of-line boundary still
        // fires and flushes the word.
        return (i + 2).min(line.len());
    }
    state.in_single = b != SQUOTE;
    if !state.in_single {
        state.ansi_single = false;
    }
    i + 1
}

/// The `$` arm of the scan: `$( … )` is consumed as a pair (it opens a region),
/// `$'…'` likewise — the pair is the ANSI-C span's opener, so the scanner stands
/// inside the span two bytes later, exactly where the tokenizer stands
/// (task #156) — an unquoted `${ … }` region is consumed whole, like a
/// quoted one (task #777), and a plain `$` is one word byte.
pub(super) fn advance_dollar(state: &mut ScanState, line: &[u8], i: usize) -> usize {
    state.word_active = true;
    if line.get(i + 1) == Some(&b'{')
        && let Some(resume) = scan_brace_at(line, i)
    {
        return resume;
    }
    if line.get(i + 1) == Some(&b'(') || line.get(i + 1) == Some(&SQUOTE) {
        if line.get(i + 1) == Some(&SQUOTE) {
            state.in_single = true;
            state.ansi_single = true;
        } else {
            state.paren_depth = state.paren_depth.saturating_add(1);
        }
        return i + 2;
    }
    i + 1
}
