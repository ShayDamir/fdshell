// mutants: --include-test fdshell --include-test cond_blocks --include-test loops

//! The mid-run keyword block: a block that opens a cond part after `&&` / `||`
//! is skipped **whole inside the run**, the rule
//! `segment/group/span.rs::skip_group` records for a `{ …; }` cond part ("A group
//! after `&&` is a cond part: skip its span, never flush the run before it").
//! The run keeps the block's bytes, none of the block's own `;` is a top-level
//! separator, and the cond layer splits the operators with its block-opacity
//! rule (`cond/boundary/block.rs`).

use super::length::{list_seed, opener_closer, opener_len};
use crate::bytes::continuation::{leading_gap, leading_pair_gap};
use crate::comment::scan_block;
use crate::keywords::{function_def_name, keyword_delta, statement_prefix_len, time_prefix_len};
use crate::scan::Quotes;
use crate::segment::book::Book;
use crate::segment::group;

/// Skip the keyword block (`if`/`for`/`while`/`until`/`case`/`wait`) or the
/// `name() { … }` definition that opens a cond part at the word start `book.i`:
/// `Some(resume)` with the cursor moved past the block's span, `None` when the
/// word opens no block (the caller advances over it as word data). An unclosed
/// span also opens the book's mid-run flag, the REPL's continuation signal
/// (task #294).
///
/// The caller owns the three-way command-position split ([`group::group_at_run`],
/// the same rule `group::opener::scan` applies to a `{`): a *run-start* keyword
/// (`Some(true)`) belongs to [`super::open`] (the block segment with its heredoc
/// region modes), a cond part mid-run (`Some(false)`) is this span, and a
/// keyword-shaped *argument* (`None`) is word data. A brace word never comes
/// here: the scanner tests `group::opens_at` first, and [`opener_len`] answers
/// `None` for it, so `{ …; }` stays owned by `segment/group.rs`.
///
/// The span end is the separator that closes the closing keyword's run: the
/// block's bytes stay in the run, a trailing operator written before that
/// separator (`done && echo y`) stays with them for the cond layer to
/// re-split, and the `;` after the closer ends the statement as usual. An
/// unclosed span resumes at the end of input, and every resume is strictly
/// past the word start, so the scan never stalls on `true && while`.
pub(in crate::segment) fn skip(line: &[u8], book: &mut Book<'_>) -> Option<usize> {
    if group::group_at_run(line, book.start, book.i) != Some(false) {
        return None;
    }
    let tail = line.get(book.i..).unwrap_or(b"");
    let mut quotes = book.state.quotes();
    // `group_at_run`'s `Some(false)` covers both a cond part (`&&`/`||`)
    // and a pipeline stage (`|`); the stage's `time [-p]` prefix is not
    // transparent for a *definition* (task #861), so the flag tells
    // `span_end` which of the two this word is.
    let (resume, closed) = span_end(
        line,
        tail,
        book.i,
        &mut quotes,
        group::stage_at_run(line, book.start, book.i),
    )?;
    book.state.set_quotes(quotes);
    book.state.word_active = false;
    book.midrun_open |= !closed;
    book.i = resume;
    Some(resume)
}

/// The exclusive end of the block span opening at the word start `i` of `tail`,
/// `None` when the word opens no block. A keyword block is seeded past the
/// `time [-p]` prefix run and the keyword itself (the same seed
/// `keyword_block` computes) and scanned to depth 0: the span ends at the
/// separator that closes the closing keyword's run (`scan_block`'s `start`),
/// so a `;` after the closer still ends the statement and everything written
/// between the closer and that separator (`done && echo y`) stays in the run
/// for the cond layer to re-split. A function definition is scanned by the
/// definer arm's own body-span owner (`brace::scan_definer_body`), carrying the
/// quote state out of the body exactly like `skip_group`; a bodyless definer word
/// claims **no** span here, so the run keeps its `;` split. An unclosed span ends
/// at the end of input.
///
/// The stage arm [`super::stage`] reuses this span rule, with one
/// difference: its `stage` flag refuses a `time [-p]`-prefixed definer
/// (task #861, the definer arm below) — the command-position gate in
/// front of the two arms is otherwise the only difference.
///
/// The keyword branch is gated on the **shared run-start scorer**
/// [`keyword_delta`] `== Some(1)` — `opener_len` only measures the word. The
/// scorer is what tells a block-opening `wait` from the POSIX builtin
/// (`keyword_delta` scores the builtin `0`: no pattern keyword behind it), and
/// the cond layer re-splits only `&&`/`||`, never a `;`: a span over the
/// builtin would swallow every statement after the first `;` of the run
/// (`true && wait; echo tail`). A word the scorer rejects stays word data, so
/// the caller advances over it and the run splits at its `;` as before.
///
/// The pair is (resume, closed): the caller records a `false` closedness as the
/// book's mid-run flag, which is what makes the REPL keep reading a `true &&
/// while :; do echo hi` buffer (task #294).
pub(super) fn span_end(
    line: &[u8],
    tail: &[u8],
    i: usize,
    quotes: &mut Quotes,
    stage: bool,
) -> Option<(usize, bool)> {
    // bash removed every `\<newline>` pair **before tokenizing**, so the head
    // word starts behind them and the seed counts their bytes (task #765) — the
    // same arithmetic [`super::keyword::keyword_block`] gives the run-start span.
    let head = leading_pair_gap(tail);
    let prefix = statement_prefix_len(tail.get(head..).unwrap_or(b"")).unwrap_or(0);
    let keyword = tail.get(head + prefix..).unwrap_or(b"");
    // The seed — the keyword's own end in `line` — is read **once** (CATCHING_
    // MUTANTS rule 27): the scorer's gate and the block scan share the one
    // offset, so it cannot drift between the ask and the report (task #765).
    let seed = opener_len(keyword).map(|kw_len| (kw_len, i + head + prefix + kw_len));
    if let Some((kw_len, after_kw)) =
        seed.filter(|(_, aw)| keyword_delta(keyword, line, *aw) == Some(1))
    {
        let mut start = after_kw;
        // The same seed place and the same opener-closer seed
        // [`super::keyword::keyword_block`] gives the run-start span, so a `for`
        // list word, a `case` match word and a closer of another kind never end
        // this span (tasks #306, #309, #310). Task #436's decision belongs to the
        // top-level scan: this span is a mid-run construct, so its report is not
        // recorded (the third field is dropped on purpose).
        let closer = opener_closer(keyword, line, after_kw);
        let (_end, closed, _) = scan_block(
            line,
            after_kw,
            quotes,
            &mut start,
            closer,
            list_seed(closer, kw_len),
        );
        let resume = if closed {
            start.saturating_sub(1)
        } else {
            line.len()
        };
        return Some((resume, closed));
    }
    // The definer's word start in `line`, read **once** (rule 27): the gate and
    // the body scan share the one offset. The body span is the definer arm's own
    // owner, so a `( … )` body follows the run-start arm exactly (task #802) and
    // the quote state carries out of the body like `skip_group`'s does.
    let word_at = i + head;
    let word = tail.get(head..).unwrap_or(b"");
    // A pipeline stage's `time [-p]` prefix is not transparent for a
    // *definition* (task #861): bash rejects `echo a | time f() { … }`
    // (rc 2) while `x && time f() { … }` runs, and the central definer
    // gate in `function_def_name` now claims the prefixed shape, so a
    // stage refuses it here — the run keeps its `;` split and the
    // body's `}` stays a stray closer. The keyword arm above already
    // seeded past the prefix for `time while` and keeps doing so: the
    // parse layer runs `time` as the stage's word 0 (rc 127, the
    // documented stage asymmetry), not a definition. The prefix test
    // reads past the leading gap: `open_at_word` can reach this arm
    // at the space behind the `|` (word start is the cursor's own
    // business, task #816), so `word` may lead with whitespace.
    let gap = leading_gap(tail);
    if stage
        && time_prefix_len(tail.get(gap..).unwrap_or(b"")).is_some()
        && function_def_name(word, line, word_at).is_some()
    {
        return None;
    }
    let (close, closed) = crate::brace::scan_definer_body(line, word, word_at, quotes)?;
    Some((if closed { close } else { line.len() }, closed))
}

#[cfg(test)]
mod tests;
