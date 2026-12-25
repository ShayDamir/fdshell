// mutants: -C --lib -C --test -C pattern -C --test -C unset_expand -- -E 'test(/^substitute::/) | binary(pattern) | binary(unset_expand)'

//! The body scanner of a `${ … }` region (task #174): the byte-level reader
//! behind `brace.rs::read_until_close`, so a body carries its nested regions
//! whole and only the `}` that closes them ends it. The rule, one clause per
//! pin of `scan/tests.rs`:
//!
//! 1. a byte the word mask marks as quoted is **data** — the mask is the
//!    substitute layer's quote truth, because the tokenizer strips the quote
//!    markers from the word text (`mask.rs` header) — **but the quote region
//!    containing the byte must have opened inside the braces**: a word wrapped
//!    in quotes marks every byte, yet bash expands inside double quotes, so a
//!    region opened before the `${` must not shield the scanner's machinery
//!    (`scan/span.rs::Quoter`, the array-boundary pins of
//!    `array_fields/tests.rs`); an enclosing region resuming after an inner
//!    pair closed is marked `QuotedResume` and reads unquoted too (task
//!    #796);
//! 2. an unquoted escape pair `\X` is skipped whole (LESSONS: "POSIX #4.1
//!    escapes: the pair must be skipped by every byte-level scanner, and
//!    folded at every word surface");
//! 3. a `$(` span — which covers `$(( … ))`, one paren depth deeper — is
//!    skipped whole, paren depth counted over unquoted bytes only (the sibling
//!    rules `param_op/word/truncated.rs` and `paren_scan` count by);
//! 4. a backtick span is skipped whole, the same pair rule as
//!    `param_op/word/truncated.rs::closed_tick`;
//! 5. a nested `${` opens a level and its `}` closes it;
//! 6. only then does the first remaining `}` close the body.
//!
//! Deliberate differences from the models it is compared to:
//! `brace_expand/gobbler.rs` and `region_scan/brace.rs` also count a plain
//! `{`/`(` as a level — that is brace-expansion's and the scan layer's rule,
//! their own owners' pins; for a bash `${ … }` body a plain `(` or `{` opens
//! nothing (measured 2026-12-07: `v='a(b}c'; ${v#a(b}` → `}c`,
//! `v='a{b}c'; ${v#a{b}` → `}c`), so the plain-paren and plain-brace rows of
//! `scan/tests.rs` are the controls that kill a "count every brace" shortcut,
//! exactly as task #520's `<VT>` control. Every consumed byte lands in the
//! body — a skipped span is still body bytes — so the word's mask, its quote
//! spans and `origin` stay aligned with the text every arm slices (LESSONS:
//! "The pattern's quote mask is the word's mask slice").

use error_stack::Report;
use sys::ShortCStr;

use crate::error::resolve::ResolveError;
use crate::mask::MaskBit;
use crate::substitute::mask::Counting;

pub(in crate::substitute) mod span;

/// Read the braced body from the stream (positioned just past the `{`).
/// `mask` and the word index of the first body byte (`body_start`) form the
/// quoting context — byte indices come from `Counting`'s own count.
/// `false` when the input ends before any `}` closes a level — the caller then
/// prints the body verbatim, exactly as the old first-`}` reader did.
pub(super) fn scan_body(
    peek: &mut Counting<'_>,
    mask: &[MaskBit],
    body_start: usize,
) -> Result<(ShortCStr, bool), Report<ResolveError>> {
    let q = span::Quoter::new(mask, body_start);
    let mut body = ShortCStr::new();
    let mut depth: usize = 0;
    loop {
        let Some(b) = peek.next() else {
            return Ok((body, false));
        };
        if !q.quoted(peek.consumed() - 1) {
            match b {
                b'\\' => {
                    q.push(&mut body, b)?;
                    if let Some(c) = peek.next() {
                        q.push(&mut body, c)?;
                    }
                    continue;
                }
                b'$' if matches!(peek.peek(), Some(&b'(')) => {
                    peek.next();
                    q.push(&mut body, b)?;
                    q.push(&mut body, b'(')?;
                    q.paren_span(peek, &mut body)?;
                    continue;
                }
                b'$' if matches!(peek.peek(), Some(&b'{')) => {
                    peek.next();
                    q.push(&mut body, b)?;
                    q.push(&mut body, b'{')?;
                    depth += 1;
                    continue;
                }
                b'`' => {
                    q.push(&mut body, b)?;
                    q.tick_span(peek, &mut body)?;
                    continue;
                }
                b'}' if depth == 0 => return Ok((body, true)),
                b'}' => depth -= 1,
                _ => {}
            }
        }
        q.push(&mut body, b)?;
    }
}

#[cfg(test)]
mod tests;
