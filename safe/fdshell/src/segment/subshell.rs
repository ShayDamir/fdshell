// mutants: --include-test fdshell --include-test subshell

//! The `( … )` subshell branch of the segment scan (task #316): the opener
//! gate, the run-position rule and the span skip, mirroring `segment/group.rs`
//! shape for shape — the subshell is the group's twin with the paren pair in
//! place of the brace pair and a forked child in place of the current shell.
//! The shared predicates are what the cond layer (`cond/boundary.rs`) and the
//! group's tail walk (`segment/group/span.rs`) read.

use crate::bytes::continuation::continuation_free;
use crate::keywords::statement_prefix_len;
use crate::scan::ScanState;
use crate::scan::heredoc;
use crate::segment::book::Book;
use crate::segment::group::stage_at_run;
use block::subshell_block;
use core::cmp::Ordering;

mod block;
pub(super) mod opener;
pub(super) mod pair;

pub(crate) use pair::{Step, step, word_at};

/// The byte that lets a `(` be a subshell opener: **any** byte but `(` — the
/// glued `(echo` form is the control operator too (task #750), and a following
/// `(` is the only exclusion, so the arithmetic `((` never reaches this gate.
/// The word-start test stays the callers' own: the segment scan reaches this
/// gate only at a word start, and the pair rule ([`step`]) applies the
/// command-position rule of [`at_run`].
fn is_opener_boundary(b: &u8) -> bool {
    *b != b'('
}

/// The `(` byte at `i` in `line` is the subshell opener's **shape**: any byte
/// but `(` follows it, or there is none — end of input counts as a boundary (the
/// group's rule, task #402). Every caller applies the command-position rule
/// ([`at_run`]) that keeps an argument `(` a word, and the pair rule ([`step`])
/// excludes the `((` pair itself.
pub(crate) fn opens_at(line: &[u8], i: usize) -> bool {
    line.get(i) == Some(&b'(') && line.get(i + 1).is_none_or(is_opener_boundary)
}

/// What the `(` at `paren` is, seen from the run that starts at `start`:
/// `Some(true)` starts a new statement (the run before it is empty), so the
/// subshell is a block; `Some(false)` starts a cond part mid-run (the run ends
/// with `&&` / `||`) **or a pipeline stage** (the run ends with the tokenizer's
/// lone `|`, task #749 — the group's stage fold, `segment/group/stage.rs`), so
/// the subshell's text is opaque data inside the statement and its span is
/// skipped whole; `None` is command word data — a `(` in an argument position
/// (`echo (`, `m=(1`).
///
/// bash removed every `\<newline>` pair **before tokenizing**, so the run is read
/// without them (task #765): a run whose pair is all it holds is an **empty** run
/// (`\<newline>( echo a; )` opens), exactly as `group_at_run` reads the group's.
pub(crate) fn at_run(line: &[u8], start: usize, paren: usize) -> Option<bool> {
    let body = continuation_free(line.get(start..paren).unwrap_or(b""), None);
    let body = body.trim_ascii();
    if body.is_empty() || statement_prefix_len(body).is_some_and(|len| len == body.len()) {
        // A run that is nothing but a statement prefix (`!`, `time`) still
        // opens the subshell as its statement (task #96).
        Some(true)
    } else if trails_cond_op(body) || stage_at_run(line, start, paren) {
        Some(false)
    } else {
        None
    }
}

/// The run trails a cond operator behind a statement prefix (`x && !`,
/// `x && ! !`): strip trailing standalone `!` words, then read the operator.
fn trails_cond_op(body: &[u8]) -> bool {
    let mut rest = body;
    while let Some(shorter) = rest
        .strip_suffix(b"!")
        .filter(|before| before.last().is_none_or(u8::is_ascii_whitespace))
    {
        rest = shorter.trim_ascii_end();
    }
    rest.ends_with(b"&&") || rest.ends_with(b"||")
}

/// Take the subshell branch of the segment scan at the `(` the scanner found at
/// a word start (mirror of [`crate::segment::group::open`]): the flush claims
/// only the line's heredoc bodies scanned so far, the span is pushed, and the
/// cursor is rewound past it with the line's resume floor.
pub(super) fn open<'a>(line: &'a [u8], book: &mut Book<'a>) {
    let (paren, line_start) = (book.i, book.line_start);
    let pre_resume = book.flush_line(line, line_start, paren);
    // A statement prefix written alone before the `(` (`! ( … )`, `time ( … )`)
    // belongs to the span, the group's `span_start` rule: the parse hook that
    // owns the prefix sees one statement.
    let block_start = prefix_start(line, book.start, paren);
    let (segment, resume, floor) = subshell_block(
        line,
        paren,
        block_start,
        book.state.quotes(),
        pre_resume,
        line_start,
    );
    book.segments.push(segment);
    // The subshell's span ends the **statement** it opens, so it ends the
    // physical line only when the statement does — the group's resume/floor
    // rule, task #305 (the floor the line already carries outranks the resume
    // when the span ends the line, so the scan never lands inside a claimed
    // region).
    let line_end = heredoc::line_end_after(line, paren);
    let new_start = if matches!(resume.cmp(&line_end), Ordering::Less) {
        line_start
    } else {
        resume
    };
    book.rewind(resume, new_start, floor, resume >= line_end);
}

/// The span start of a subshell statement: the `(` at `paren`, or the first
/// non-whitespace byte of the run when the run before it is nothing but a
/// statement prefix (`!` / `time [-p]`).
fn prefix_start(line: &[u8], run_start: usize, paren: usize) -> usize {
    let raw = line.get(run_start..paren).unwrap_or(b"");
    let trimmed = raw.trim_ascii();
    if statement_prefix_len(trimmed).is_some_and(|len| len == trimmed.len()) {
        return run_start + (raw.len() - raw.trim_ascii_start().len());
    }
    paren
}

/// Skip the whole `( … )` subshell at `i` (a nested subshell in the same
/// statement, or a subshell inside a cond run): its text is opaque, so the scan
/// resumes just past its closing paren (or at the end of input if unclosed).
pub(crate) fn skip_paren(line: &[u8], i: usize, state: &mut ScanState) -> (usize, bool) {
    let mut quotes = state.quotes();
    let (close, closed) = quotes.scan_paren_block(line, i + 1);
    state.set_quotes(quotes);
    state.word_active = false;
    let resume = if closed { close + 1 } else { line.len() };
    (resume, closed)
}

#[cfg(test)]
mod tests;
