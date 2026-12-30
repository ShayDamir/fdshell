// mutants: --include-test fdshell --include-test function_keyword

//! The closed definer body's statement span behind a cond operator (task
//! #856): the gate and the walk that extend a definer whose closing brace
//! is followed, past its redirect tail, by a bare `&&`/`||`.

use crate::scan::Quotes;

/// The closed body's span, extended over a cond operator behind its redirect
/// tail: a bare `&&`/`||` past a horizontal-whitespace (or line-continuation)
/// gap from `end` rides the block text through
/// [`crate::segment::group::statement_end`], the group's own statement walk,
/// so a nested group or subshell behind the operator stays one statement
/// and the cond layer splits it. Without such an operator the span stays
/// `end` (the closer plus redirect tail) with the old `end + 1` resume — a
/// plain word behind the brace stays the next statement, and the
/// define-and-call idiom keeps its pin.
pub(super) fn extend(
    line: &[u8],
    end: usize,
    start: usize,
    quotes: Quotes,
) -> (usize, usize, bool, bool) {
    if cond_operator_ahead(line, end, quotes) {
        let (sep, resume, tail_closed) =
            crate::segment::group::statement_end(line, end, quotes, start);
        (sep, resume, tail_closed, true)
    } else {
        (end, end + 1, true, true)
    }
}

/// Whether a bare `&&` or `||` stands past the gap from `end`, in the quote
/// state the body scan carried out: whitespace and `\<newline>` pairs only
/// (a newline, `;` or `#` ends the statement, so the operator behind one is
/// the next statement's, not the definer's), and only outside quotes,
/// backticks, regions and an active word — an operator written in quoted
/// text or as word data is not a cond operator.
fn cond_operator_ahead(line: &[u8], mut i: usize, quotes: Quotes) -> bool {
    let mut state = quotes.scan_state();
    while matches!(line.get(i), Some(b' ') | Some(b'\t'))
        || matches!(line.get(i..i + 2), Some(b"\\\n"))
    {
        i = state.advance(line, i);
    }
    !(state.in_quote
        || state.in_single
        || state.in_backtick
        || state.paren_depth != 0
        || state.word_active)
        && matches!(line.get(i..i + 2), Some(b"&&") | Some(b"||"))
}

#[cfg(test)]
mod tests;
