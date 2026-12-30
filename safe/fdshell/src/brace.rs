// mutants: --include-test fdshell --include-test group --include-test loops

mod block;
mod definer_body;
mod paren;
mod statement_end;

use crate::keywords::{claimed_tail_len, function_def_name, opens_a_block};
use crate::scan::{Boundary, Quotes, boundary, skip_comment};

/// If `part` opens a `name() { … }` **or** `name() ( … )` block, return its
/// statement span as `(sep, resume, tail_closed, closed)`: `sep` is the
/// separator position the span ends at, `resume` is where the scan continues
/// from, and `tail_closed` reports whether every nested construct behind a
/// cond operator in the tail closed. `quotes` is the quote state at `start`,
/// and `start` is `part`'s first byte in `line` (the definer gate's contract).
/// The body span's own rule lives in [`definer_body`]; this gate is the
/// definer-word test in front of it, plus the unclosed fallback for a run
/// with no body opener — the claim that makes `f()` alone answer
/// `'f()' is missing its closing '}'`. A closed body followed (past its
/// redirect tail) by a bare `&&`/`||` extends to the end of its statement,
/// so the cond layer sees the operator inside one text and gates on the
/// definer's status; with no such operator the span stays the closer plus
/// redirect tail, exactly as [`definer_body`] answered it.
pub(crate) fn scan_function_block(
    line: &[u8],
    part: &[u8],
    start: usize,
    quotes: &mut Quotes,
) -> Option<(usize, usize, bool, bool)> {
    function_def_name(part, line, start)?;
    Some(match definer_body::span(line, part, start, quotes) {
        Some((end, true)) => statement_end::extend(line, end, start, *quotes),
        Some((end, closed)) => (end, end + 1, true, closed),
        None => {
            let (end, closed) = brace_block_behind_a_head(line, start, quotes);
            (end, end + 1, true, closed)
        }
    })
}

/// The definer's body span with **no** unclosed fallback: `None` when the run
/// holds no body opener. This is the mid-run arm's entry
/// ([`crate::segment::block::midrun`]): a bodyless definer word (`x && f()`)
/// claims no span there and keeps the run's `;` split, while the run-start arm
/// above keeps the unclosed claim through [`scan_function_block`]'s fallback —
/// the two answers the pin `segment/block/midrun/tests.rs` holds (task #802).
pub(crate) fn scan_definer_body(
    line: &[u8],
    part: &[u8],
    start: usize,
    quotes: &mut Quotes,
) -> Option<(usize, bool)> {
    function_def_name(part, line, start)?;
    definer_body::span(line, part, start, quotes)
}

/// If `part` is an arithmetic-`for` head with a `{ …; }` body written behind it
/// (task #394), return that block — the definer arm's shape, because the head plays
/// the definer's role: the run it is written alone in opens the block, and the parse
/// layer sees the head and its body as one statement. A head with a `do … done`
/// body behind it is not this arm's: the keyword row owns it.
///
/// The body stays **brace-only** here by design (task #802): bash rejects
/// `for ((i=0;i<2;i++)) ( echo x )` with a syntax error (rc 2, measured), so the
/// two arms' bodies differ where bash's grammars differ, and the definer's own
/// span owner ([`definer_body`]) is not this arm's.
pub(crate) fn scan_arith_for_block(
    line: &[u8],
    part: &[u8],
    start: usize,
    quotes: &mut Quotes,
) -> Option<(usize, bool)> {
    opens_a_block(part, line, start).then(|| brace_block_behind_a_head(line, start, quotes))
}

/// The `{ …; }` block written behind a head word, at or after the byte its own
/// text starts at ([`Quotes::scan_brace_block`]'s scan) — the arithmetic-`for` arm's body,
/// and the definer arm's fallback when its body search finds no opener.
///
/// The span ends at the closing brace **plus the redirect words behind it**
/// (task #180): a redirection written on a definition belongs to the definition
/// and is applied at every call, so the tail must travel inside the span, exactly
/// as a keyword block's tail does (POSIX #2.4, `parse/block_tail.rs`). The claim
/// is redirect-only ([`claimed_tail_len`]); a plain word behind the brace stays
/// outside, and the define-and-call idiom keeps its pin.
fn brace_block_behind_a_head(line: &[u8], start: usize, quotes: &mut Quotes) -> (usize, bool) {
    let brace = brace_opener(line, start, *quotes);
    let (close_pos, closed) = quotes.scan_brace_block(line, brace + 1);
    (span_end(line, close_pos, *quotes), closed)
}

/// The span's exclusive end behind a block's closer: the closer's own byte **plus
/// the redirect words behind it** (task #180), the claim both of `brace`'s body
/// arms share — the definer's paren and brace bodies ([`definer_body`]) and the
/// arithmetic-`for` arm's — so the tail rule cannot drift between them. Closer-
/// agnostic: it reads the tail bytes, never the closer.
fn span_end(line: &[u8], close: usize, quotes: Quotes) -> usize {
    let end = line.len().min(close + 1);
    end + claimed_tail_len(line.get(end..).unwrap_or(b""), quotes)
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
