//! The shared `( … )` block scan of the brace machinery: the walk the
//! subshell commands in `segment/subshell/` run (task #316), the sibling of
//! [`Quotes::scan_brace_block`] with the same quote/heredoc/comment rules and the
//! paren pair of the subshell grammar in place of the brace pair.

// mutants: -C --lib -C --test -C subshell -- -E 'test(/^brace::/) | binary(subshell)'

use crate::keywords::{Glue, Pairing, Place, after, scores};
use crate::scan::{Boundary, Quotes, boundary, heredoc, skip_comment};
use crate::segment::subshell::{self, Step};

impl Quotes {
    /// Scan forward from `i` (just after an opening `(`) to the matching `)`,
    /// tracking quotes, backticks, `$( )` and nested subshells. Updates `quotes`.
    /// Returns `(closing_paren_position, block_was_closed)`.
    ///
    /// The paren pair moves the depth through the shared pair rule
    /// ([`subshell::step`], task #750): a bare `(` in command position opens, every
    /// other bare `(` is the walk's nesting, and a `)` closes only at nesting 0,
    /// outside an open keyword block and not behind a definer pair. The word walk
    /// feeds the same [`Pairing`] and [`Place`] flags the cond scans carry, so a
    /// `case` arm's `)` is the arm's here too. A `((` arithmetic region is consumed
    /// whole by [`crate::scan::ScanState`] (`paren_depth`), so its bytes never reach
    /// the pair rows below.
    pub(crate) fn scan_paren_block(&mut self, line: &[u8], mut i: usize) -> (usize, bool) {
        let mut state = self.scan_state();
        let mut depth = 1;
        let mut run_start = i;
        let mut place = Place::Command;
        let mut pairing = Pairing::new();
        let mut opened = 0usize;
        while let Some(&b) = line.get(i) {
            // The quote conjuncts this line used to carry are **subsumed**
            // (CATCHING_MUTANTS rule 24 — the operand's proof leaves it nothing to
            // do): the pair rule's `quoted` argument already excludes every quote
            // span, and the opener row's `at_run` never sees a quoted `(` — the
            // scan starts outside quotes, so the quote's opening byte is always in
            // the run and the run ends on it or on quote data, never on `&&` /
            // `||`.
            let bare = state.paren_depth == 0;
            // No here-doc operator-word jump here (the brace scan's `<<}` rule has
            // no paren twin): the operand walk stops at `)` (`token_word_end`), so
            // the bytes an operator word covers never contain a paren, and a `$(`
            // operand is `ScanState`'s region — the jump cannot move the depth.
            if bare {
                if state.at_word_start() && !matches!(b, b'(' | b')') {
                    let (word, end) = subshell::word_at(line, i);
                    if scores(word, line, end, place) {
                        pairing.apply(word, line, end);
                    }
                    place = after(word, line, end, place, Glue::None, None, &[]);
                }
                match subshell::step(
                    line,
                    i,
                    run_start,
                    &mut opened,
                    pairing.is_open(),
                    state.in_quote || state.in_single || state.in_backtick,
                ) {
                    Step::Opener => {
                        depth += 1;
                        run_start = i + 1;
                        i += 1;
                        continue;
                    }
                    Step::Closer => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                        i += 1;
                        continue;
                    }
                    Step::Data => {}
                }
            }
            let kind = boundary(line, i, &state);
            if kind == Boundary::Char {
                i = state.advance(line, i);
                continue;
            }
            state.word_active = false;
            place = Place::Command;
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
        *self = state.quotes();
        (i, depth == 0)
    }
}

#[cfg(test)]
mod tests;
