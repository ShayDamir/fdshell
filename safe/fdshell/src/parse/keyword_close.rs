// mutants: -C --lib -- -E 'test(/^parse::/)'

//! The shared closer scan for the `[[ … ]]` and `((expr))` raw-byte keywords
//! (task #823): both bodies ride the one `ScanState::paren_depth` counter
//! (`scan/advance/bracket.rs` raises/lowers it for `[[`/`]]`; `advance`
//! consumes a top-level `((` pair and balances inner `(` / `)`), so one
//! walk finds either closer, quote-, backtick- and escape-safe.

use crate::parse::line::ParsedLine;
use crate::scan::ScanState;

/// What a `[[ … ]]` / `((expr))` `detect` found: the plain command, or the
/// command as the first stage of a pipeline whose tail follows the closer.
pub(crate) enum Detect {
    /// A plain `[[ … ]]` / `((expr))` statement: only whitespace behind the closer.
    Plain(ParsedLine),
    /// A pipeline whose first stage is the command: `tail_start` is the byte
    /// just past the closer, the pipe tail (whitespace, then `|`) follows.
    PipelineFirst {
        parsed: ParsedLine,
        tail_start: usize,
    },
}

/// The first index at which `paren_depth` returns to 0 walking
/// `ScanState::advance` from the opener at `opener_start`, or `None` when the
/// line ends inside the region.
///
/// The return is the byte **after the advance that zeroed the depth**: for
/// `[[ … ]]` that advance consumed the whole `]]` (a unit), so the return is
/// just past the closer; for `((expr))` it consumed only the closing pair's
/// first `)` (inner `(` / `)` balance one byte at a time), so the caller
/// checks the second `)` at the return index and the tail starts one byte
/// past it — the same first-return rule `for_block/arith/region::measure`
/// uses. A spurious zeroing (a stray `)` or `]]` inside another open region)
/// returns just as early: the callers' closer-pair validation rejects it.
pub(crate) fn closer_end(line: &[u8], opener_start: usize) -> Option<usize> {
    let mut state = ScanState::new();
    let mut i = state.advance(line, opener_start);
    while state.paren_depth > 0 && !(i..line.len()).is_empty() {
        i = state.advance(line, i);
    }
    (state.paren_depth == 0).then_some(i)
}

/// The byte just past a trailing closer `pair` on the trimmed line, or
/// `None` when the line does not end with one. The fallback for a depth
/// walk that never returns: a `(` inside a `${ … }` region whose
/// `scan_brace_at` declines (e.g. `${v#(}`) raises the counter past the
/// closer, and the `strip_suffix` shape the walks replaced still owns
/// those plain statements. A suffix end is the plain form only — the
/// pipe tail was already decided by the walk.
pub(crate) fn suffix_end(line: &[u8], pair: &[u8]) -> Option<usize> {
    let end = line
        .iter()
        .rposition(|b| !b.is_ascii_whitespace())?
        .checked_add(1)?;
    let start = end.checked_sub(pair.len())?;
    (line.get(start..end) == Some(pair)).then_some(end)
}

/// What follows a validated closer: only whitespace, a pipeline tail, or
/// anything else (a malformed report for the caller).
pub(crate) enum Tail {
    /// Only whitespace (or nothing) behind the closer.
    Plain,
    /// Whitespace, then a bare `|` — the next byte is not `|` (`||` is the
    /// cond layer's, and `detect` must not misread one) and not `&` (`|&`
    /// is no pipe token for fdshell generally, so it stays malformed).
    Pipeline,
    /// Any other tail: a trailing word, a redirect, `||`, `|&`, …
    Malformed,
}

/// Classify the bytes behind a validated closer at `end`.
pub(crate) fn tail(line: &[u8], end: usize) -> Tail {
    let mut i = end;
    while line.get(i).is_some_and(|b| b.is_ascii_whitespace()) {
        i += 1;
    }
    match line.get(i) {
        None => Tail::Plain,
        Some(b'|') if !matches!(line.get(i + 1), Some(b'|') | Some(b'&')) => Tail::Pipeline,
        _ => Tail::Malformed,
    }
}

#[cfg(test)]
mod tests;
