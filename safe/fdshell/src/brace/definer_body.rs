// mutants: -C --lib -C --test -C function_keyword -- -E 'test(/^brace::/) | binary(function_keyword)'

//! The definer's **body span** at byte granularity (task #802): the body opener
//! is the first `{` or non-filler `(` past the definer words, and the span is
//! that opener's own pair machinery plus the redirect-only tail claim behind its
//! closer. The token-granularity twin is
//! [`crate::parse::function_block::body_opener`] — one rule, two granularities
//! (LESSONS: "Byte-level definer words must be the tokenizer's tokens").
//!
//! A `(` is not automatically an opener: the `((` arithmetic pair is the
//! arithmetic command's word (`crate::scan::ScanState::advance` consumes its
//! region whole, so the walk never sees the pair's second byte), and a `( )` pair
//! is the definer's own parameter-list filler ([`filler_paren`], the leniency
//! family `function f ( ) {` — accepted today). Comment text is opaque to the walk
//! (task #518). A run with **no** opener answers `None`, which
//! [`crate::brace::scan_function_block`] turns into today's unclosed-brace claim —
//! what makes `f()` alone answer `'f()' is missing its closing '}'`.

use super::{scan_brace_block, scan_paren_block};
use crate::keywords::{definer_len, filler_paren};
use crate::scan::{Boundary, Quotes, boundary, skip_comment};

/// The definer's body opener: the brace pair or the paren pair.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Opener {
    Brace,
    Paren,
}

/// The body span behind the definer words of `part`, whose first byte sits at
/// `start` in `line` (the definer gate's contract), updated in place through
/// `quotes` exactly as [`scan_brace_block`] does. `None` = the run holds **no
/// body opener** (the caller's own definer gate already answered the word test),
/// which is [`crate::brace::scan_definer_body`]'s answer and
/// [`crate::brace::scan_function_block`]'s cue for its unclosed fallback.
pub(super) fn span(
    line: &[u8],
    part: &[u8],
    start: usize,
    quotes: &mut Quotes,
) -> Option<(usize, bool)> {
    // The seed — past the definer words, `f()`'s `)` included (`definer_len` is
    // the same owner `segment/group/prefix.rs::definer_at_run` measures its
    // filler with) — is what the search walks from.
    let seed = start.checked_add(definer_len(part, line, start)?)?;
    let (close, closed) = match opener(line, seed, *quotes)? {
        (Opener::Brace, at) => scan_brace_block(line, at + 1, quotes),
        (Opener::Paren, at) => scan_paren_block(line, at + 1, quotes),
    };
    // The span ends at the closer **plus the redirect words behind it**
    // (task #180), the claim the arithmetic-`for` arm shares
    // (`super::span_end`): a redirection written on a definition belongs to the
    // definition and is applied at every call, so the tail travels inside the span
    // for both body kinds (`f() ( echo x ) > f`).
    Some((super::span_end(line, close, *quotes), closed))
}

/// The body opener at or after `seed`: the walk is [`super::brace_opener`]'s own
/// shape — the shared [`ScanState`] advance and the comment arm of task #518, so a
/// brace or paren written in comment text is not the opener — with the paren rows
/// of the definer's body rule added.
fn opener(line: &[u8], seed: usize, quotes: Quotes) -> Option<(Opener, usize)> {
    let mut state = quotes.scan_state();
    let mut i = seed;
    loop {
        if (i..line.len()).is_empty() {
            return None;
        }
        if boundary(line, i, &state) == Boundary::Comment {
            i = skip_comment(line, i);
            continue;
        }
        if let Some(kind) = shape(line, i) {
            return Some((kind, i));
        }
        i = state.advance(line, i);
    }
}

/// The opener shape of the byte at `i`: a `{`, or a `(` that is neither the `((`
/// arithmetic pair nor the definer's `( )` filler. Every other byte is walked
/// over — the plain words between the definer and its body are the documented
/// leniency (`f() echo { a; }` is claimed today, `f() echo ( a )` mirrors it).
fn shape(line: &[u8], i: usize) -> Option<Opener> {
    match line.get(i)? {
        b'{' => Some(Opener::Brace),
        b'(' if line.get(i + 1) == Some(&b'(') => None,
        b'(' if filler_paren(line, i) => None,
        b'(' => Some(Opener::Paren),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
