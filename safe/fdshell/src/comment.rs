// mutants: --test-lib
mod depth_delta;

use crate::keywords::{Closer, Pairing, Place};
use crate::scan::{Boundary, Quotes, boundary, heredoc, skip_comment};

/// Scan forward from `i` looking for the matching closing keyword (the scan's
/// pairing empties). Updates `quotes` and `start` as side effects.
/// Returns `(end_position, block_was_closed, stray_closer)`.
///
/// `stray_closer` is task #436's record (see [`Pairing::observe`]): the offset of
/// the first closer word in command position that pairs with nothing, `None`
/// when the walk sees none. It
/// is the **scan's** report — a caller that walks the top level passes it on to
/// the segment bookkeeping, a caller that scans text it will not run ignores it.
///
/// `open` is the closer the scanned text's **own** block requires (task #309):
/// the scan starts inside the block, so its opener word is never read, and the
/// pairing it seeds pops only a closer of that kind — a `while` span survives a
/// `fi` written in its body, an `if` span survives a `done`, and a mismatched
/// closer is word data (see [`Pairing`]).
///
/// `seed` is the [`Place`] of the scanned text's first word: a command
/// position, or the block's own word list — a `for` block is scanned from just
/// past its `for`, so its list has no opener word for the scorer to read and
/// the caller seeds it with [`Place::Words`] (task #306,
/// [`depth_delta`'s seed][depth_delta::depth_delta]). Only the run the scan
/// begins in reads the seed: a word list never crosses a separator.
pub(crate) fn scan_block(
    line: &[u8],
    mut i: usize,
    quotes: &mut Quotes,
    start: &mut usize,
    open: Closer,
    mut seed: Place,
) -> (usize, bool, Option<usize>) {
    let mut state = quotes.scan_state();
    let mut run_quotes = state.quotes();
    let mut run_backtick = state.in_backtick;
    let mut pairing = Pairing::new();
    pairing.open(open);
    // A glued `case` clause terminator (`;;`, `;&`, `;;&`) re-seeds the
    // next word-bearing run with [`Place::Pattern`]: bash reads the
    // pattern word behind it as a word list, so an opener-shaped pattern
    // (`if)`) must not open a block. The seed persists across empty runs
    // (the terminator's own second `;`/`&`, a newline behind it) until the
    // first word-bearing run reads it, and re-seeds only when the innermost
    // open block is `Esac`, so a `;;` inside a nested `if`/`while` body
    // re-seeds nothing.
    while i <= line.len() && pairing.is_open() {
        let kind = boundary(line, i, &state);
        if kind == Boundary::Char {
            i = state.advance(line, i);
            continue;
        }
        // A separator or comment boundary ends the current word.
        state.word_active = false;
        let raw_untrimmed = line.get(*start..i).unwrap_or(b"");
        let lead = raw_untrimmed
            .iter()
            .take_while(|&&b| b.is_ascii_whitespace())
            .count();
        let raw = raw_untrimmed.trim_ascii();
        let base = *start + lead;
        // The run's keywords pair with the open blocks (its sum is what used to
        // be the loop's `depth`; the pairing carries it now).
        depth_delta::depth_delta(
            line,
            raw,
            base,
            run_quotes,
            run_backtick,
            seed,
            &mut pairing,
        );
        // The seed belongs to the run the scan began in only: every later run
        // starts a command word — except the pattern word behind a glued
        // clause terminator, whose re-seed arms below. A word-bearing run
        // consumes the re-seed (the next run is a command again); an empty
        // run consumes nothing, so the seed the terminator armed survives
        // the terminator's own second `;`/`&` and a newline behind it until
        // the first word-bearing run reads it. The re-seed's
        // [`Place::Pattern`] seed was already applied by the run's own
        // [`depth_delta`] call, so the reset here is unconditional.
        if !raw.is_empty() {
            seed = Place::Command;
        }
        if terminator_at(line, i, &kind) && pairing.top() == Some(Closer::Esac) {
            seed = Place::Pattern;
        }
        if kind == Boundary::Comment {
            i = skip_comment(line, i);
            *start = i;
        } else if let Some(resume) = heredoc::skip(line, *start, i) {
            // A heredoc body is opaque: its lines carry no block keywords.
            i = resume;
            *start = i + 1;
        } else {
            *start = i + 1;
            i += 1;
        }
        run_quotes = state.quotes();
        run_backtick = state.in_backtick;
    }
    *quotes = state.quotes();
    (i, !pairing.is_open(), pairing.stray())
}

/// Whether the boundary at `i` ends a `case` clause: a **glued** terminator
/// (`;;`, `;&`, `;;&`). The `&` spellings reach here as a `Separator` (the
/// `pair_at_byte` predicate excludes the glued `&`), so the glued `&` behind
/// the `;`s is the test — byte adjacency, not [`crate::scan::bg::is_bg`]:
/// the `&` of `;&`/`;;&` is a clause-terminator operator, and a glued
/// `&word` (`;&if)`) is still the terminator, where `is_bg`'s async-operator
/// shape (a `&` standing alone) refuses it. A spaced `; ;` or `; &` is no
/// terminator (bash rejects both), so the gluedness check is the predicate
/// itself: `pair_at_byte` accepts the spaced pair and cannot stand in for it.
fn terminator_at(line: &[u8], i: usize, kind: &Boundary) -> bool {
    match kind {
        Boundary::SemiSemi => line.get(i + 1) == Some(&b';'),
        Boundary::Separator => {
            line.get(i + 1) == Some(&b'&')
                || (line.get(i + 1) == Some(&b';') && line.get(i + 2) == Some(&b'&'))
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests;
