// mutants: -C --lib -C --test -C subshell -- -E 'test(/^segment::/) | binary(subshell)'

//! The `( … )` subshell branch of the segment scan (task #316): the opener
//! gate, the run-position rule and the span skip, mirroring `segment/group.rs`
//! shape for shape — the subshell is the group's twin with the paren pair in
//! place of the brace pair and a forked child in place of the current shell.
//! The shared predicates are what the cond layer (`cond/boundary.rs`) and the
//! group's tail walk (`segment/group/span.rs`) read.

use crate::brace::scan_paren_block;
use crate::scan::ScanState;
use crate::scan::heredoc;
use crate::segment::book::Book;
use crate::segment::group::stage_at_run;
use block::subshell_block;
use core::cmp::Ordering;

mod block;
pub(super) mod opener;

/// The byte that lets a `(` be a subshell opener: whitespace, `&`, `|` — the
/// group's boundary set (`segment/group/word.rs`). A following `(` is no
/// boundary, so the arithmetic `((` never reaches this gate.
fn is_opener_boundary(b: &u8) -> bool {
    b.is_ascii_whitespace() || *b == b'&' || *b == b'|'
}

/// The `(` byte at `i` in `line` opens a subshell: the byte after it is
/// whitespace, `&`, `|`, or there is none — end of input counts as a boundary
/// (the group's rule, task #402), and every caller applies the command-position
/// rule ([`at_run`]) that keeps an argument `(` a word. The tokenizer keeps `(`
/// a word byte, so the glued `(cat` never reaches this gate: its byte sits
/// mid-word, where the scanner's word-start check never lands.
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
pub(crate) fn at_run(line: &[u8], start: usize, paren: usize) -> Option<bool> {
    let body = line.get(start..paren).unwrap_or(b"").trim_ascii();
    if body.is_empty() {
        Some(true)
    } else if body.ends_with(b"&&") || body.ends_with(b"||") || stage_at_run(line, start, paren) {
        Some(false)
    } else {
        None
    }
}

/// The `)` byte at `i` is the subshell's closer: the byte before it is the
/// name word's `(` and the byte before that `(` is a word byte (the name), so
/// the `f()` definer pair is the definer's, not the subshell's — every other
/// `)` at a word start closes. `( )`'s own pair (the `(` preceded by a
/// boundary) and `()` (no byte before the `(`) are not the definer's, and both
/// close. The token-level twin is `parse/subshell_block`'s boundary rule
/// (task #316).
pub(crate) fn closes_at(line: &[u8], i: usize) -> bool {
    // The `)` is the definer pair's when the byte before it is the name
    // word's `(` and the byte before that `(` is a word byte (the name).
    let open = i.checked_sub(1).and_then(|p| line.get(p));
    let name = i.checked_sub(2).and_then(|p| line.get(p));
    let definer_pair = open == Some(&b'(') && name.is_some_and(|b| !b.is_ascii_whitespace());
    !definer_pair
}

/// Take the subshell branch of the segment scan at the `(` the scanner found at
/// a word start (mirror of [`crate::segment::group::open`]): the flush claims
/// only the line's heredoc bodies scanned so far, the span is pushed, and the
/// cursor is rewound past it with the line's resume floor.
pub(super) fn open<'a>(line: &'a [u8], book: &mut Book<'a>) {
    let (paren, line_start) = (book.i, book.line_start);
    let pre_resume = book.flush_line(line, line_start, paren);
    let (segment, resume, floor) =
        subshell_block(line, paren, book.state.quotes(), pre_resume, line_start);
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

/// Skip the whole `( … )` subshell at `i` (a nested subshell in the same
/// statement, or a subshell inside a cond run): its text is opaque, so the scan
/// resumes just past its closing paren (or at the end of input if unclosed).
pub(crate) fn skip_paren(line: &[u8], i: usize, state: &mut ScanState) -> (usize, bool) {
    let mut quotes = state.quotes();
    let (close, closed) = scan_paren_block(line, i + 1, &mut quotes);
    state.set_quotes(quotes);
    state.word_active = false;
    let resume = if closed { close + 1 } else { line.len() };
    (resume, closed)
}

#[cfg(test)]
mod tests;
