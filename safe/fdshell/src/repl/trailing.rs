// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! Trailing-open check: does the buffer end in an open quote, backtick,
//! `$( )`, a dangling top-level `&&`/`||` followed only by whitespace, or a
//! dangling `\` outside a comment (bash's readline asks PS2 and joins the next
//! line)?

use crate::bytes::{ESCAPE, LINE_BREAK};
use crate::scan::{Boundary, ScanState, boundary, last_op};

/// `true` when `line` ends in an open quote (double or single)/backtick/`$( )`,
/// in a top-level `&&`/`||` operator followed only by whitespace, or in a dangling
/// `\`.
pub(super) fn trailing_open(line: &[u8]) -> bool {
    // The shared state-aware walk (task #492), read here at the whole-buffer
    // granularity: `line.len()` plus one includes the end-of-input boundary. The
    // operator it reports is the buffer's last *token*, so an operator inside a
    // quote, a span or a comment is word data and answers "not open". The `+`
    // is a `saturating_add` method call, which generates no mutants
    // (CATCHING_MUTANTS rule 24).
    let (state, op) = last_op::walk(line, line.len().saturating_add(1));
    if state.in_quote || state.in_single || state.in_backtick || state.paren_depth > 0 {
        return true;
    }
    // The REPL's own rule, and the reason the two granularities differ: this one
    // demands whitespace to the end of the buffer, so a `#` comment after the
    // operator is input the REPL executes at once — while the segment scanner
    // reads the same input as one cond list, because comment text is discarded
    // (task #492). Both answers are pinned.
    if matches!(op, Some((pos, len)) if tail_is_whitespace(line, pos + len)) {
        return true;
    }
    // A dangling `\` is bash's line continuation, and the buffer carries no
    // newline to pair it with (`read_line` strips it), so the pair only forms
    // once PS2 has been asked for (task #766). The run is counted from the end
    // because consumption is greedy left-to-right: an odd run leaves the last
    // `\` unpaired (`a\` continues, `a\\` is an escaped backslash and ends the
    // line). Quotes are already answered above, so a `\` here is bare — but a
    // `#` comment's text is not scanned for escapes at all, so it never dangles.
    dangling_escape(line) && !comment_covers_tail(line)
}

/// `true` when a bare `#` comment on the buffer's last physical line reaches the
/// end of it, covering any `\` there. Read through the scan's own rules
/// ([`boundary`], [`ScanState::advance`]) and never a byte compare, so an
/// escaped `\#`, a `#` inside a quote and a `#` behind a word stay word data —
/// and only a real comment stops the continuation.
fn comment_covers_tail(line: &[u8]) -> bool {
    // The tail starts at the buffer's last break, and the break is the walk's own
    // first step: `boundary` answers `Separator` on it, so the arm below moves
    // past it and no `+ 1` is left here to mutate away (CATCHING_MUTANTS rule 3).
    let head = line.iter().rposition(|&b| b == LINE_BREAK).unwrap_or(0);
    let mut state = ScanState::new();
    let mut i = head;
    // `get(i).is_some()` is the loop bound's own method: the `i == line.len()`
    // iteration it omits answered `Separator` and only cleared `word_active`
    // before the loop ended, so the bound change is a no-op by construction
    // and generates no comparison mutant (CATCHING_MUTANTS rules 18/24).
    while line.get(i).is_some() {
        match boundary(line, i, &state) {
            Boundary::Comment => return true,
            Boundary::Char => i = state.advance(line, i),
            // The starting break, a `;`, a bare `&` or a `;;` ends the word but
            // not the line, so a comment behind one still covers the tail (the
            // walk resets `word_active` the way [`last_op::walk`] does).
            _ => {
                state.word_active = false;
                i += 1;
            }
        }
    }
    false
}

/// `true` when `line` ends in a `\` whose backslash run is odd — the unpaired
/// head of a `\<newline>` pair that the next line would close.
fn dangling_escape(line: &[u8]) -> bool {
    let run = line.iter().rev().take_while(|&&b| b == ESCAPE).count();
    run % 2 == 1
}

/// `true` when `line[from..]` is all whitespace (or empty).
fn tail_is_whitespace(line: &[u8], from: usize) -> bool {
    line.get(from..)
        .is_some_and(|tail| tail.iter().all(|b| b.is_ascii_whitespace()))
}

#[cfg(test)]
mod tests;
