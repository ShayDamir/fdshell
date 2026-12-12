// mutants: -C --lib -C --test -C group -C --test -C loops -- -E 'test(/^brace::/) | binary(group) | binary(loops)'

mod block;
mod paren;

pub(crate) use block::scan_brace_block;
pub(crate) use paren::scan_paren_block;

use crate::keywords::{claimed_tail_len, function_def_name, opens_a_block};
use crate::scan::{Boundary, Quotes, boundary, skip_comment};

/// If `part` opens a `name() { … }` block, return the exclusive end position
/// and whether the block was closed. `quotes` is the quote state at `start`,
/// and `start` is `part`'s first byte in `line` (the definer gate's contract).
pub(crate) fn scan_function_block(
    line: &[u8],
    part: &[u8],
    start: usize,
    quotes: Quotes,
) -> Option<(usize, bool)> {
    function_def_name(part, line, start)?;
    Some(brace_block_behind_a_head(line, start, quotes))
}

/// If `part` is an arithmetic-`for` head with a `{ …; }` body written behind it
/// (task #394), return that block — the definer arm's shape, because the head plays
/// the definer's role: the run it is written alone in opens the block, and the parse
/// layer sees the head and its body as one statement. A head with a `do … done`
/// body behind it is not this arm's: the keyword row owns it.
pub(crate) fn scan_arith_for_block(
    line: &[u8],
    part: &[u8],
    start: usize,
    quotes: Quotes,
) -> Option<(usize, bool)> {
    opens_a_block(part, line, start).then(|| brace_block_behind_a_head(line, start, quotes))
}

/// The `{ …; }` block written behind a head word, at or after the byte its own
/// text starts at ([`scan_brace_block`]'s scan) — one body for the definer arm and
/// the arithmetic-`for` arm, so the two cannot drift.
///
/// The span ends at the closing brace **plus the redirect words behind it**
/// (task #180): a redirection written on a definition belongs to the definition
/// and is applied at every call, so the tail must travel inside the span, exactly
/// as a keyword block's tail does (POSIX #2.4, `parse/block_tail.rs`). The claim
/// is redirect-only ([`claimed_tail_len`]); a plain word behind the brace stays
/// outside, and the define-and-call idiom keeps its pin.
fn brace_block_behind_a_head(line: &[u8], start: usize, quotes: Quotes) -> (usize, bool) {
    let brace = brace_opener(line, start, quotes);
    let mut quotes = quotes;
    let (close_pos, closed) = scan_brace_block(line, brace + 1, &mut quotes);
    let end = line.len().min(close_pos + 1);
    let tail = claimed_tail_len(line.get(end..).unwrap_or(b""), quotes);
    (end + tail, closed)
}

/// The first `{` at or after `start`: the definer arm's naive byte search, with
/// the one arm comments are opaque to byte scanners (task #518) — the shared
/// walk's gate and advance, so a comment row is skipped whole and a brace written
/// in comment text is not the body's opener. Bytes that are not a gated comment
/// row land exactly where the naive search landed. The end of the walk is the
/// range's own `is_empty`, not a `<` bound: the bound only re-probed a position no
/// search in the body can match, so it was a shield for a `<`→`<=` mutant no test
/// can see (CATCHING_MUTANTS rule 18).
fn brace_opener(line: &[u8], start: usize, quotes: Quotes) -> usize {
    let mut state = quotes.scan_state();
    let mut i = start;
    loop {
        if (i..line.len()).is_empty() {
            break;
        }
        if line.get(i) == Some(&b'{') {
            return i;
        }
        if boundary(line, i, &state) == Boundary::Comment {
            i = skip_comment(line, i);
            continue;
        }
        i = state.advance(line, i);
    }
    line.len()
}

#[cfg(test)]
mod tests;
