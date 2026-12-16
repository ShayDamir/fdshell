//! The positional scan of a braced body (`param_op.rs`), split out for the line
//! budget: the operator precedence is positional, so the scan walks
//! left-to-right and the first operator wins. Both spellings of the
//! word-carrying family are in that precedence — the colon spelling and the bare
//! one (`${v+a#y}` is the `+` arm with the word `a#y`, as in bash) — and a
//! subscript's bytes belong to the name, never to an operator.

// mutants: -C --lib -C --test -C colon -C --test -C unset_expand -C --test -C positional -C --test -C arith -C --test -C quotes -C --test -C substring -C --test -C pattern_subst -C --test -C transform -- -E 'test(/^substitute::/) | binary(colon) | binary(positional) | binary(arith) | binary(quotes) | binary(substring) | binary(pattern_subst) | binary(transform)'

use sys::ShortCStr;

use super::transform;
use super::{CaseKind, ParamOp, Spelling};

/// Splits `${name<op>word}` content at the first operator, scanned
/// left-to-right so the precedence is positional: `${v#a:}` takes the pattern
/// `a:` (bash), `${v:-x#y}` stops at the colon so `#` is part of its word, and
/// a `:` followed by a byte outside the four arm bytes is the substring marker
/// (task #175), so `${var:x:-w}` is the substring body `x:-w`.
/// A word-carrying operator needs a name in front of it, so one at index 0 opens
/// nothing (`${?}`, `${-}` and `${:-x}` keep reading as names/specials) and the
/// scan moves on; `#`/`%` keep their own index-0 reading. A `#`, `%` or `?` at
/// index 1 **behind a leading `!`** is the indirect name's own byte, not an
/// operator: bash reads `${!#}` as the argc indirection, `${!?}` as `$?`'s
/// target and `${!##a}` as `${!#}` plus the short `#` arm (task #260).
pub(in crate::substitute) fn split_operator(
    content: &ShortCStr,
) -> Option<(ShortCStr, ParamOp, ShortCStr)> {
    let bytes = content.as_bytes().ok()?;
    let mut i = 0usize;
    loop {
        let b0 = bytes.get(i).copied()?;
        let b1 = bytes.get(i + 1).copied();
        if i == 1 && bytes.first() == Some(&b'!') && matches!(b0, b'#' | b'%' | b'?') {
            i += 1;
            continue;
        }
        if i > 0 {
            if let Some(op) = word_op(b0, b1) {
                let skip = op.word_offset();
                return Some((content.get(0..i)?, op, content.get(i + skip..)?));
            }
            if let Some(op) = doubled_op(b0, b1) {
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

/// The word-carrying operator at the scan position: a `:` followed by one of the
/// four bytes is the colon spelling, the bare byte on its own is the other. The
/// arms are one table (`arm_op`); only the spelling differs. A `:` followed by a
/// byte outside the four is the substring marker (task #175) — only the colon
/// spelling can miss its arm byte, since the four bare bytes are their own arms.
/// A `:` with nothing behind it opens nothing, so the scan continues.
fn word_op(op: u8, next: Option<u8>) -> Option<ParamOp> {
    let (byte, spelling) = match op {
        b':' => (next?, Spelling::Colon),
        b'-' | b'+' | b'=' | b'?' => (op, Spelling::Bare),
        _ => return None,
    };
    arm_op(byte, spelling).or(Some(ParamOp::Substring))
}

/// The four arms, each spelled twice (`:-`/`-`, `:=`/`=`, `:+`/`+`, `:?`/`?`).
fn arm_op(op: u8, spelling: Spelling) -> Option<ParamOp> {
    match op {
        b'-' => Some(ParamOp::Default(spelling)),
        b'=' => Some(ParamOp::Assign(spelling)),
        b'+' => Some(ParamOp::Alternate(spelling)),
        b'?' => Some(ParamOp::Error(spelling)),
        _ => None,
    }
}

/// The doubled-byte operator family at the scan position: one byte, or the same
/// byte doubled. `^` upper, `,` lower, `~` toggle (the case family, the doubled
/// byte the every-byte form) and `/` the substitution family (the doubled byte
/// the every-match form). Like the word-carrying arms this family needs a name
/// in front, so it is only read at `i > 0`; the subscript keeps its bytes for
/// the name (`${a[0]^}` is the name `a[0]` with the case arm).
fn doubled_op(op: u8, next: Option<u8>) -> Option<ParamOp> {
    let double = next == Some(op);
    match op {
        b'^' => Some(ParamOp::Case(CaseKind::Upper(double))),
        b',' => Some(ParamOp::Case(CaseKind::Lower(double))),
        b'~' => Some(ParamOp::Case(CaseKind::Toggle(double))),
        b'/' => Some(ParamOp::Subst(double)),
        _ => None,
    }
}

/// The `@` transform family at the scan position: one table byte after the `@`
/// opens the operator (`@U`/`@u`/`@L` answer the case family's arms, measured
/// equal to `^^`/`^`/`,,`), and any other byte — including nothing — keeps its
/// name reading. The table is the family's whole rule and lives in
/// `transform.rs`; the operator's width is `@` + one byte.
fn transform_op(op: u8, next: Option<u8>) -> Option<ParamOp> {
    transform::op_at(op, next)
}

/// `#`/`%` with the doubled byte as the long form (`##`, `%%`).
fn pattern_op(op: u8, longest: bool) -> ParamOp {
    match (op, longest) {
        (b'#', false) => ParamOp::ShortestPrefix,
        (b'#', true) => ParamOp::LongestPrefix,
        (b'%', false) => ParamOp::ShortestSuffix,
        _ => ParamOp::LongestSuffix,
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
