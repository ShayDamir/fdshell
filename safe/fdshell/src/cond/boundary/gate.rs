//! The gate scan of a short-circuited cond-list operator (task #236): the
//! byte just past the `;` that ends the gated AND-list.

// mutants: --include-test fdshell --include-test cond_blocks --include-test group --include-test loops --include-test errexit

use crate::keywords::{Pairing, Place};
use crate::scan::{ScanState, comment_end, last_op};
use crate::segment::group::{depth, opens_at};
use crate::segment::subshell::{self, Step};

use super::{
    block::{self, Modes},
    body,
};

/// The byte just past the separator that ends the gated AND-list starting at
/// `from` (or `line.len()`): bash gates the *AND-list* a `;` ends, not the
/// rest of the statement (task #236), so a short-circuited `||` chain skips
/// to here and the list resumes ungated behind it — `echo a || if :; then
/// :; fi; break` skips the `if` and runs `break`. The scan is the region
/// rule of a *statement's* text: keyword blocks are opaque (their `;`s are
/// body bytes, paired by the shared [`block::word_delta`] scorer so the
/// block's own closer ends the pairing), a `{ …; }` group and a `( … )`
/// subshell (task #316) are opaque, and heredoc bodies are skipped whole; no
/// operator splits — only the depth-0 separator ends the gate. A word-start `#` comment runs to the end of its physical
/// line, so a separator written inside it is comment text and the gate runs to
/// that line's newline (task #296).
pub(crate) fn gate_end(line: &[u8], from: usize, state: &mut ScanState) -> usize {
    let mut i = from;
    let mut run_start = from;
    let mut group_depth: i32 = 0;
    // The subshell's paren depth (task #316): the gate shares the boundary
    // scan's rule, so a `;` inside a `( … )` body does not end the gated list.
    let mut subshell_depth: i32 = 0;
    let mut pairing = Pairing::new();
    let mut place = Place::Command;
    let mut opened = 0usize;
    // The region rule's clause/body mode, fed by this scan's own word walk: the
    // gate never splits, so its answer is `Skip` either way, and the mode keeps
    // the shared `body::step` call honest (task #304).
    let mut modes = Modes::new();
    // The gated list starts right behind the operator pair, at a fresh command
    // word: the boundary scan's word state must not swallow it (task #236).
    state.word_active = false;
    // The gate's block pairing must *close*: the block's closers are scored by
    // the same run-rule scorer the boundary scan uses — a block opened
    // inside the gated text ends at the closer of **its own kind** (task #309),
    // and the `;` behind it ends the gate.
    while let Some(&b) = line.get(i) {
        if !state.in_quote && !state.in_single && state.paren_depth == 0 {
            if state.at_word_start() {
                if b == b'#' {
                    // The gate shares the boundary scan's comment rule: a `#`
                    // at a word start comments out the rest of its physical
                    // line, so no `;` written inside it ends the gate (bash
                    // never resumes ungated inside comment text). Landing **on**
                    // the newline that ends the comment lets the `\n` arm below
                    // end the gate at depth 0 (task #296).
                    // gamma-equivalent: expr.increment on `i` -> `(i) + 1`; invariant: comment_end scans forward to the next newline from anywhere inside the comment; re-derive when: the reason's invariant stops holding
                    // #[gamma::skip(expr.increment, reason = "comment_end scans forward to the next newline from anywhere inside the comment", tag = "equivalent")]
                    i = comment_end(line, i);
                    continue;
                }
                let (delta, next) = block::word_delta(
                    line,
                    i,
                    &mut pairing,
                    // gamma-equivalent: expr.increment on `run_start` -> `(run_start) + 1`; invariant: read only when the pairing is closed, where run_start is the scan start or a heredoc newline, so a +1 shift leaves the trimmed run unchanged; re-derive when: the reason's invariant stops holding
                    // #[gamma::skip(expr.increment, reason = "read only when the pairing is closed, where run_start is the scan start or a heredoc newline, so a +1 shift leaves the trimmed run unchanged", tag = "equivalent")]
                    run_start,
                    place,
                );
                modes.scan(line, i, place, delta);
                place = next;
            }
            // The gate's brace rule is the boundary scan's own (task #193): a
            // brace moves the depth only in command position, and a counted
            // opener restarts the run, so the two scans cannot disagree.
            if opens_at(line, i) && depth::opens(line, run_start, i) {
                group_depth += 1;
                // gamma-equivalent: literal.int_increment on `1` -> `2`; invariant: the shifted run_start feeds only window-trimming helpers, and a +1 shift past the opener drops at most one whitespace byte or leaves an empty run; re-derive when: the reason's invariant stops holding
                // #[gamma::skip(literal.int_increment, reason = "the shifted run_start feeds only window-trimming helpers, and a +1 shift past the opener drops at most one whitespace byte or leaves an empty run", tag = "equivalent")]
                run_start = i + 1;
            } else if b == b'}' && depth::closes(line, run_start, i) {
                group_depth = group_depth.saturating_sub(1).max(0);
            }
            // The subshell's pair, the boundary scan's own (task #750).
            match subshell::step(
                line,
                i,
                // gamma-equivalent: expr.increment on `run_start` -> `(run_start) + 1`; invariant: at_run reads the run's trimmed text; a shift matters only when run_start sits on a word's first byte, where the pairing or group depth already masks the opener; re-derive when: the reason's invariant stops holding
                // #[gamma::skip(expr.increment, reason = "at_run reads the run's trimmed text; a shift matters only when run_start sits on a word's first byte, where the pairing or group depth already masks the opener", tag = "equivalent")]
                run_start,
                &mut opened,
                pairing.is_open(),
                false,
            ) {
                Step::Opener => {
                    subshell_depth += 1;
                    // gamma-equivalent: literal.int_increment on `1` -> `2`; invariant: the shifted run_start feeds only window-trimming helpers, and a +1 shift past the opener drops at most one whitespace byte or leaves an empty run; re-derive when: the reason's invariant stops holding
                    // #[gamma::skip(literal.int_increment, reason = "the shifted run_start feeds only window-trimming helpers, and a +1 shift past the opener drops at most one whitespace byte or leaves an empty run", tag = "equivalent")]
                    run_start = i + 1;
                }
                Step::Closer => subshell_depth = subshell_depth.saturating_sub(1).max(0),
                Step::Data => {}
            }
            if let Some(body::Step::Skip(resume)) = body::step(
                line,
                // gamma-equivalent: expr.increment on `run_start` -> `(run_start) + 1`; invariant: the window start is line_start, invariant under a +1 shift; re-derive when: the reason's invariant stops holding
                // #[gamma::skip(expr.increment, reason = "the window start is line_start, invariant under a +1 shift", tag = "equivalent")]
                run_start,
                // gamma-equivalent: expr.increment on `i` -> `(i) + 1`; invariant: the window end needs both < bytes to form a region, so a +1 shift never creates one a call early; re-derive when: the reason's invariant stops holding
                // #[gamma::skip(expr.increment, reason = "the window end needs both < bytes to form a region, so a +1 shift never creates one a call early", tag = "equivalent")]
                i,
                pairing.is_open(),
                &modes,
            ) {
                // Heredoc bodies are opaque data: the gate scan never splits
                // inside one, it resumes at the last delimiter's newline.
                i = resume;
                run_start = i;
                // gamma-equivalent: stmt.delete_assign on `state.word_active = false` -> ``; invariant: the resume lands on the delimiter's newline, whose separator arm resets word_active before any word-start decision; re-derive when: the reason's invariant stops holding
                // #[gamma::skip(stmt.delete_assign, reason = "the resume lands on the delimiter's newline, whose separator arm resets word_active before any word-start decision", tag = "equivalent")]
                // gamma-equivalent: literal.bool_flip on `false` -> `true`; invariant: the resume lands on the delimiter's newline, whose separator arm resets word_active before any word-start decision; re-derive when: the reason's invariant stops holding
                // #[gamma::skip(literal.bool_flip, reason = "the resume lands on the delimiter's newline, whose separator arm resets word_active before any word-start decision", tag = "equivalent")]
                state.word_active = false;
                continue;
            }
            if b == b'\n' || b == b';' {
                // POSIX #2.9's AND-IF-TERMINATOR (task #492): a newline behind a
                // top-level `&&`/`||` is part of the operator token, so it does
                // not end the gated list either — the gate spans it exactly as it
                // spans the same-line spelling. A `;` still ends it.
                // gamma-equivalent: expr.decrement on `i` -> `(i) - 1`; invariant: the walk only needs the operator token: one byte either side of the newline still reaches it; re-derive when: the reason's invariant stops holding
                // #[gamma::skip(expr.decrement, reason = "the walk only needs the operator token: one byte either side of the newline still reaches it", tag = "equivalent")]
                // gamma-equivalent: expr.increment on `i` -> `(i) + 1`; invariant: the walk only needs the operator token: one byte either side of the newline still reaches it; re-derive when: the reason's invariant stops holding
                // #[gamma::skip(expr.increment, reason = "the walk only needs the operator token: one byte either side of the newline still reaches it", tag = "equivalent")]
                let terminator = b == b'\n' && last_op::ends_on_operator(line, i);
                if group_depth == 0 && subshell_depth == 0 && !pairing.is_open() && !terminator {
                    return i + 1;
                }
                // A `;` inside a block still resets the gate's run: each
                // clause begins a fresh word run, so the closer at the end of
                // the block's last clause is scored on a run that ends with
                // `;` (task #236: `echo a || if :; then :; fi; break` — the
                // `fi` closes the block and *its* `;` ends the gated list).
                i += 1;
                run_start = i;
                place = Place::Command;
                state.word_active = false;
                continue;
            }
        }
        i = state.advance(line, i);
    }
    line.len()
}
