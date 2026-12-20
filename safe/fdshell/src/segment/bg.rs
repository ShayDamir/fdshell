//! Split-time validation of the plain `&` async operator (task #326): the
//! scanner consumes the `&`, so the parse layer must never see a bare one,
//! and validating **at the split** is what keeps bash's preflight property —
//! `echo a & ; echo b` is a syntax error that runs **nothing**. An invalid
//! split appends `Segment::AsyncInvalid`, which `run_script` bails on before
//! executing any segment.

// mutants: -C --lib -- -E 'test(/^segment::/)'

use super::Segment;
use super::book::Book;
use crate::scan::heredoc;

pub(super) mod split;
use split::Split;

/// Consume the async `&` at the cursor: mark the target run background, or
/// append the invalid-split marker when the split is invalid (the cursor
/// advances past the `&` either way). An invalid split also clears the
/// buffered runs: the pre-pass bails, so they must not leak into a later
/// statement's text.
///
/// The cursor rule below (the three-row table pinned by task #313's test) is
/// the **mid-line** `&`'s. A line-opening `&` whose line above claims a body
/// region never reaches this function: region lines are data, the `&` is not
/// an operator there, and the gate at the deferral decisions
/// (`segment.rs`, `Book::end_comment`) owns that case.
pub(super) fn mark<'a>(line: &'a [u8], book: &mut Book<'a>) {
    let amp = book.i;
    // One computation of the index just past the `&`, shared by both consumers —
    // the fast path below and the sole advancement rule at the end (rule 17:
    // the recomputed twin's mutants converged on this value and were recorded
    // equivalent; with one site, the load-bearing consumer sees the mutation too).
    let past_amp = amp + 1;
    let mut split = Split {
        line,
        start: book.start,
        i: book.i,
        pending: crate::bytes::continuation::trim_pair_aware(
            line.get(book.start..book.i).unwrap_or(b""),
        ),
        runs: &mut book.runs,
        segments: &mut book.segments,
        sep_since_run: book.sep_since_run,
    };
    if split.valid() {
        split.mark();
        // The `&` terminates the command list it marks: the buffered runs are
        // flushed now, so a later `&` can never target them again (bash's
        // `echo a & echo b &` is two background jobs, not one twice). The
        // book's mid-run flag is never set at this flush: an unclosed mid-run
        // span resumes at the end of input, so no `&` follows it (task #294).
        let line_start = book.line_start;
        let resume = book.flush_line(line, line_start, amp).max(book.body_floor);
        // The flush's resume is past every body region the physical line
        // claims, so no later flush of this line may resume below it.
        book.body_floor = resume;
        // Command text behind the `&` on the same physical line is a **new
        // statement** (task #313): the scan resumes right after the `&` and
        // keeps the line's start, so the suffix's flush indexes the line's
        // whole region list and claims the regions its own operators own.
        // A line that ends at the `&` (blank, or a `#` comment behind it)
        // keeps jumping past the body regions.
        book.i = if line_continues(line, amp) {
            past_amp
        } else {
            resume
        };
        book.start = book.i;
        // The `&` terminates the run it marked: no `;` precedes it any more.
        book.sep_since_run = false;
    } else {
        book.segments.push(Segment::AsyncInvalid);
        book.runs.clear();
    }
    book.state.word_active = false;
    // Sole advancement rule: a flush that resumed at or before the `&` (an
    // empty target, a body-floor clamp) must never park the cursor on the
    // `&` it just consumed — the scan would re-read it forever.
    if book.i <= amp {
        book.start = past_amp;
        book.i = past_amp;
    }
}

/// `true` when command text follows the `&` on its own physical line: the
/// bytes behind it, up to the line's newline, are non-blank and open with
/// something other than a `#` comment. A comment-behind-`&` line ends at the
/// `&`, so the scan keeps the body-region jump.
fn line_continues(line: &[u8], amp: usize) -> bool {
    let end = heredoc::line_end_after(line, amp);
    let tail = line.get(amp + 1..end).unwrap_or(b"").trim_ascii();
    !tail.is_empty() && !tail.starts_with(b"#")
}

/// A line whose first non-blank byte is `&` follows `i` (a newline split
/// defers its flush so the `&` can claim the runs buffered above it). The
/// callers gate the deferral on the **one** definition of an opaque body
/// (`scan::heredoc::skip`, asked for the physical line): it survives only when
/// that line claims nothing; a line that claims a region ends itself with the
/// region attached and the `&` line below is region data (task #468).
pub(super) fn async_ahead(line: &[u8], i: usize) -> bool {
    let mut j = i + 1;
    while matches!(line.get(j), Some(&b' ') | Some(&b'\t')) {
        j += 1;
    }
    line.get(j) == Some(&b'&')
}

#[cfg(test)]
mod tests;
