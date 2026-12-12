//! The shared `( … )` block scan of the brace machinery: the walk the
//! subshell commands in `segment/subshell/` run (task #316), the sibling of
//! [`scan_brace_block`] with the same quote/heredoc/comment rules and the
//! paren pair of the subshell grammar in place of the brace pair.

// mutants: -C --lib -C --test -C subshell -- -E 'test(/^brace::/) | binary(subshell)'

use crate::scan::{Boundary, Quotes, boundary, heredoc, skip_comment};
use crate::segment::subshell;

/// Scan forward from `i` (just after an opening `(`) to the matching `)`,
/// tracking quotes, backticks, `$( )` and nested subshells. Updates `quotes`.
/// Returns `(closing_paren_position, block_was_closed)`.
///
/// The paren pair moves the depth only in **command position** (task #316,
/// [`subshell`]): a `(` glued into an argument word (`m=(1`, `f(`, `(cat`) is
/// word data, and the closer is a `)` at a word start — the word-start rule
/// the tokenizer's own separator split (`parse/token/step/sep.rs`) gives it.
/// A `((` arithmetic region is consumed whole by [`crate::scan::ScanState`]
/// (`paren_depth`), so its bytes never reach the pair rows below.
pub(crate) fn scan_paren_block(line: &[u8], mut i: usize, quotes: &mut Quotes) -> (usize, bool) {
    let mut state = quotes.scan_state();
    let mut depth = 1;
    let mut run_start = i;
    while let Some(&b) = line.get(i) {
        // The quote conjuncts this line used to carry are **subsumed**
        // (CATCHING_MUTANTS rule 24 — the operand's proof leaves it nothing to
        // do): the closer row's `at_word_start` already excludes every quote
        // span, and the opener row's `at_run` never sees a quoted `(` — the
        // scan starts outside quotes, so the quote's opening byte is always in
        // the run and the run ends on it or on quote data, never on `&&` /
        // `||`. The `$(`-region conjunct stays: a run ending `&&` inside
        // `$( … )` passes `at_run`, and only `paren_depth` knows the region is
        // open there.
        let bare = state.paren_depth == 0;
        // No here-doc operator-word jump here (the brace scan's `<<}` rule has
        // no paren twin): the operand walk stops at `)` (`token_word_end`), so
        // the bytes an operator word covers never contain a paren, and a `$(`
        // operand is `ScanState`'s region — the jump cannot move the depth.
        if bare
            && b == b'('
            && subshell::opens_at(line, i)
            && subshell::at_run(line, run_start, i).is_some()
        {
            depth += 1;
            run_start = i + 1;
            i += 1;
            continue;
        }
        if bare && state.at_word_start() && b == b')' && subshell::closes_at(line, i) {
            depth -= 1;
            if depth == 0 {
                break;
            }
            i += 1;
            continue;
        }
        let kind = boundary(line, i, &state);
        if kind == Boundary::Char {
            i = state.advance(line, i);
            continue;
        }
        state.word_active = false;
        if kind == Boundary::Comment {
            i = skip_comment(line, i);
        } else if let Some(resume) = heredoc::skip(line, run_start, i) {
            // A heredoc body is opaque: parens in it do not close the block.
            i = resume;
        } else {
            i += 1;
        }
        run_start = i;
    }
    *quotes = state.quotes();
    (i, depth == 0)
}

#[cfg(test)]
mod tests;
