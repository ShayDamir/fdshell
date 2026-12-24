// mutants: -C --lib -- -E 'test(/^bytes::/)'

//! The execution-unit trim the pair rule owns: leading and trailing
//! whitespace off — **except** the byte that closes a trailing escape pair
//! when that byte is whitespace (space, tab or newline), which is the pair's
//! tail rather than padding and has to reach the tokenizer whole.
//!
//! For a `\<newline>` pair the fold drops both bytes (task #766); for an
//! escaped space or tab the tokenizer's `read_escape` keeps both bytes and
//! substitution drops the backslash, so the escaped byte survives as word
//! content (task #818). Either way a trim that ate the byte left a bare `\`,
//! which is bash's end-of-**input** shape (a literal backslash) and is
//! byte-identical to the join, so no site downstream of the trim could tell
//! the two apart.
//!
//! The predicate reads the pair's own tail off the raw slice, and the slice
//! it is handed never ends on a break the scan did not consume as a pair's
//! tail: the walk stops at a plain break, so that break sits outside
//! `start..i` ([`crate::scan::advance`]), and the REPL accumulates a line
//! only while it ends trailing-open, which for a line ending in `\` means an
//! odd run. So the run of `\` immediately before the trailing whitespace
//! run is odd exactly when its last `\` escapes the first whitespace byte:
//! an odd run keeps one whitespace byte (the escaped one; whitespace
//! behind it is still padding and is dropped), an even run is an escaped
//! backslash plus padding and takes the plain trim.

use super::super::ESCAPE;

/// The text of one execution unit, trimmed as the pair rule asks.
pub(crate) fn trim_pair_aware(raw: &[u8]) -> &[u8] {
    let head = raw.trim_ascii_start();
    let tail = head.trim_ascii_end();
    if tail.len() >= head.len() || !escaped_tail(tail) {
        return tail;
    }
    head.get(..tail.len() + 1).unwrap_or(tail)
}

/// Whether `tail` (the unit with trailing whitespace already off) ends in an
/// **unpaired** `\`: the run of `\` at its end is odd, so the last one
/// escapes the whitespace byte that followed it.
fn escaped_tail(tail: &[u8]) -> bool {
    tail.iter().rev().take_while(|&&b| b == ESCAPE).count() % 2 == 1
}
