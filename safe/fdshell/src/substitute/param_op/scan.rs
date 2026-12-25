//! The positional scan of a braced body (`param_op.rs`), split out for the line
//! budget: the operator precedence is positional, so the scan walks
//! left-to-right and the first operator wins. Both spellings of the
//! word-carrying family are in that precedence — the colon spelling and the bare
//! one (`${v+a#y}` is the `+` arm with the word `a#y`, as in bash) — and a
//! subscript's bytes belong to the name, never to an operator.

// mutants: --include-test fdshell --include-test colon --include-test unset_expand --include-test positional --include-test arith --include-test quotes --include-test substring --include-test pattern_subst --include-test transform

use sys::ShortCStr;

use crate::mask::MaskBit;
use crate::substitute::brace::scan::span::Quoter;

use super::ParamOp;

mod ops;
use ops::{doubled_op, pattern_op, transform_op, word_op};

/// Splits `${name<op>word}` content at the first operator, scanned
/// left-to-right so the precedence is positional: `${v#a:}` takes the pattern
/// `a:` (bash), `${v:-x#y}` stops at the colon so `#` is part of its word, and
/// a `:` followed by a byte outside the four arm bytes is the substring marker
/// (task #175), so `${var:x:-w}` is the substring body `x:-w`.
/// A word-carrying operator needs a name in front of it, so one at index 0 opens
/// nothing (`${?}`, `${-}` and `${:-x}` keep reading as names/specials) and the
/// scan moves on; `#`/`%` keep their own index-0 reading. A `#` or `?` at
/// index 1 **behind a leading `!`** is the indirect name's own byte, not an
/// operator: bash reads `${!#}` as the argc indirection, `${!?}` as `$?`'s
/// target and `${!##a}` as `${!#}` plus the short `#` arm (task #260). A `%`
/// at index 1 behind `!` opens the suffix arm on the parameter `!` itself
/// (task #784), so `${!%a}` / `${!%%a}` read as name `!` with the pattern.
///
/// `mask` and `body_start` are the braced body's quoting context, read through
/// [`Quoter`] — the same region rule the body scanner and the separator scan use
/// (clause 1) — because the anchor byte behind a `/` is syntax only where it is
/// **unquoted**: the tokenizer strips the quote markers, so `'`/`"` never reach
/// this scan and the mask is the only trace of `${v/'#a'/X}`'s quote (task #746).
pub(in crate::substitute) fn split_operator(
    content: &ShortCStr,
    mask: &[MaskBit],
    body_start: usize,
) -> Option<(ShortCStr, ParamOp, ShortCStr)> {
    let bytes = content.as_bytes().ok()?;
    let q = Quoter::new(mask, body_start);
    let mut i = 0usize;
    loop {
        let b0 = bytes.get(i).copied()?;
        let b1 = bytes.get(i + 1).copied();
        if i == 1 && bytes.first() == Some(&b'!') && matches!(b0, b'#' | b'?') {
            i += 1;
            continue;
        }
        if i > 0 {
            if let Some(op) = word_op(b0, b1) {
                let skip = op.word_offset();
                return Some((content.get(0..i)?, op, content.get(i + skip..)?));
            }
            if let Some(op) = doubled_op(b0, b1, q.quoted(body_start + i + 1)) {
                let skip = op.word_offset();
                return Some((content.get(0..i)?, op, content.get(i + skip..)?));
            }
            if let Some(op) = transform_op(b0, b1) {
                // The family's width is `@` + one byte, whatever arm the byte
                // answers: `@u` borrows the case arm's single spelling, whose
                // own width would slice one byte too few and make `u` the
                // pattern argument.
                return Some((content.get(0..i)?, op, content.get(i + 2..)?));
            }
            if b0 == b'[' {
                i = past_subscript(bytes, i)?;
                continue;
            }
        }
        if matches!(b0, b'#' | b'%') {
            let longest = b1 == Some(b0);
            let skip = 1 + usize::from(longest);
            return Some((
                content.get(0..i)?,
                pattern_op(b0, longest),
                content.get(i + skip..)?,
            ));
        }
        i += 1;
    }
}

/// The index after a subscript: a `[` that opens the name's subscript keeps its
/// bytes for the name (`${a[-1]-q}` is the array element `a[-1]` with the word
/// `q`, not the name `a[` — bash keeps `name[…]` as the name). An unclosed `[`
/// ends the scan, since no byte inside a subscript is an operator.
fn past_subscript(bytes: &[u8], open: usize) -> Option<usize> {
    let inner = bytes.get(open + 1..)?;
    let depth = inner.iter().position(|&b| b == b']')?;
    Some(open + 1 + depth + 1)
}

#[cfg(test)]
mod tests;
