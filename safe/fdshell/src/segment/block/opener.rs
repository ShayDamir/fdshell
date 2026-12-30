//! The run-opening gate shared by the segment scanner's two boundaries: a run
//! opens a keyword block or a `name() { … }` definition. The separator arm and
//! the plain-`&` arm read it identically, so a `&` that is a run's first
//! boundary cannot flush an incomplete block as a statement (task #354).
//! The arm dispatches that read the gate — the word-start arm
//! ([`open_at_word`]) and the plain-`&` arm ([`open_at_amp`]) — live here too;
//! each owner they call keeps its own span rule.

// mutants: --test-lib

use super::{midrun, stage};
use crate::brace::{scan_arith_for_block, scan_function_block};
use crate::bytes::continuation::leading_gap;
use crate::keywords::{first_word_end, keyword_delta, leading_ws, time_prefix_len};
use crate::parse::pipeline_pipe;
use crate::scan::Quotes;
use crate::segment::bg;
use crate::segment::book::Book;
use crate::segment::{group, subshell};

/// `true` when the run `raw` starting at `start` opens a block: a block-opening
/// keyword word (`keyword_delta == Some(1)`, which scores a quoted keyword word
/// `None` — a quoted `case`/`if` is a command word, task #247), a
/// `name() { … }` definition, or an arithmetic-`for` head written alone in the run
/// (task #394 — the head scores `None` too, so this gate is what opens its block).
/// `quotes` is the scanner's quote state at the cursor, and an empty run opens
/// nothing.
pub(in crate::segment) fn opens_run(line: &[u8], raw: &[u8], start: usize, quotes: Quotes) -> bool {
    let part = raw.trim_ascii();
    if part.is_empty() {
        return false;
    }
    // The definer gate walks `line` from the run's first non-space byte. bash
    // removed every `\<newline>` pair **before tokenizing**, so the run's first
    // word — the keyword, the definer head, the arithmetic-`for` head — starts
    // behind them and every seed counts their bytes (task #765).
    let head = leading_gap(part);
    let def_start = start + leading_ws(raw) + head;
    let word = part.get(head..).unwrap_or(b"");
    // The two span owners hand their quote state back through `&mut`, and the
    // caller only asks *whether* a run opens: the state stays the scanner's own.
    let mut carried = quotes;
    // A pipeline stage's `time [-p]` prefix is not transparent for a
    // *definition* (task #861): the central definer gate in
    // `keywords::function_def_name` now claims `time f() { … }`, but
    // bash rejects `echo a | time f() { … }` (rc 2) while `x && time f() { … }`
    // runs, so a stage run suppresses the definer claim here — the run
    // flushes as a statement and the body's `}` stays a stray closer,
    // as `midrun::span_end` refuses the same shape. The keyword arm
    // keeps its span (`time while` behind a `|` is the documented
    // rc-127 stage asymmetry), and an unprefixed stage definer still
    // opens, as bash accepts it.
    let definer = scan_function_block(line, word, def_start, &mut carried).is_some();
    let stage_prefixed_definer =
        definer && is_stage_run(line, start) && time_prefix_len(word).is_some();
    keyword_delta(word, line, first_word_end(word, def_start)) == Some(1)
        || (definer && !stage_prefixed_definer)
        || scan_arith_for_block(line, word, def_start, &mut carried).is_some()
}

/// The run starting at `start` is a pipeline stage: the byte before its
/// first non-whitespace byte is the tokenizer's lone pipe (`stage_at_run`'s
/// rule, read backwards from the run the `|` flush left behind). A `||`
/// cond operator, a quoted/escaped `|`, or a `>|`-absorbed pipe is no
/// stage, by the same byte test.
fn is_stage_run(line: &[u8], start: usize) -> bool {
    let mut i = start;
    while i > 0 && line.get(i - 1).is_some_and(|b| b.is_ascii_whitespace()) {
        i -= 1;
    }
    // `i` is one past the preceding byte; `i == 0` means no preceding byte.
    if i == 0 || line.get(i - 1) != Some(&b'|') {
        return false;
    }
    (i < 2 || line.get(i - 2) != Some(&b'|')) && pipeline_pipe(line, i - 1)
}

/// The plain-`&` boundary. A run that opens a block is opened as a **block**:
/// the `&` sits inside the block's text, where the body's own scan marks the
/// statement background. A run that opens nothing is the statement split
/// ([`bg::mark`], task #326). `in_block` mirrors the separator arm's rule:
/// inside an already-scanned block a keyword word is statement content, never a
/// new block.
pub(in crate::segment) fn open_at_amp<'a>(line: &'a [u8], book: &mut Book<'a>, in_block: bool) {
    let raw = line.get(book.start..book.i).unwrap_or(b"");
    if in_block || !opens_run(line, raw, book.start, book.state.quotes()) {
        bg::mark(line, book);
        return;
    }
    // The separator arm clears the flag before opening a block and `open` does
    // not: a word left active past the span eats a `#` written behind it.
    book.state.word_active = false;
    super::open(line, raw, book);
}

/// The word-start boundary: each owner of a span that opens at a word start is
/// asked in turn, and a run that opens nothing is the scanner's plain advance.
/// `in_block` mirrors the plain-`&` arm's rule: inside an already-scanned block
/// a keyword word is statement content, never a new block.
pub(in crate::segment) fn open_at_word<'a>(line: &'a [u8], book: &mut Book<'a>, in_block: bool) {
    let opener = !in_block && book.state.at_word_start();
    if opener && group::opens_at(line, book.i) {
        group::opener::scan(line, book);
    } else if opener && subshell::opens_at(line, book.i) {
        // The `( … )` subshell (task #316): the gate's own boundary set excludes
        // a following `(`, so `((` stays the arithmetic command.
        subshell::opener::scan(line, book);
    } else if opener && midrun::skip(line, book).is_some() {
        // A keyword block that opens a cond part mid-run: `skip` moved the
        // cursor past its whole span, so its `;` never splits the run and the
        // cond layer splits the operators.
    } else if opener && stage::skip(line, book).is_some() {
        // A keyword block that opens a pipeline stage mid-run: `skip` moved the
        // cursor past its whole span, so its `;` never splits the run and the
        // pipeline parser splits the stages.
    } else {
        book.i = book.state.advance(line, book.i);
    }
}

#[cfg(test)]
mod tests;
