//! The operator table of the braced-body scan (`scan.rs`), split out for the
//! line budget: each family answers whether its byte opens an operator at the
//! scan position, and the scan owns only the positional precedence and the word
//! slice. The arms are written once and the spelling is data on them.

// mutants: -C --lib -C --test -C colon -C --test -C unset_expand -C --test -C positional -C --test -C arith -C --test -C quotes -C --test -C substring -C --test -C pattern_subst -C --test -C transform -- -E 'test(/^substitute::/) | binary(colon) | binary(positional) | binary(arith) | binary(quotes) | binary(substring) | binary(pattern_subst) | binary(transform)'

use crate::substitute::param_op::{CaseKind, ParamOp, Spelling, subst::anchor, transform};

/// The word-carrying operator at the scan position: a `:` followed by one of the
/// four bytes is the colon spelling, the bare byte on its own is the other. The
/// arms are one table (`arm_op`); only the spelling differs. A `:` followed by a
/// byte outside the four is the substring marker (task #175) — only the colon
/// spelling can miss its arm byte, since the four bare bytes are their own arms.
/// A `:` with nothing behind it opens nothing, so the scan continues.
pub(super) fn word_op(op: u8, next: Option<u8>) -> Option<ParamOp> {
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
/// the every-match form, and — behind a **single** `/` — bash's `#`/`%` anchor
/// byte, task #746: `${v/#a/X}` anchors at the value's start, `//` never
/// anchors). `quoted` is the byte behind the operator's region rule: an anchor
/// byte in a quote region that opened inside the braces is pattern data
/// (`${v/'#a'/X}`), an enclosing `"${…}"` region reads unquoted. Like the
/// word-carrying arms this family needs a name in front, so it is only read at
/// `i > 0`; the subscript keeps its bytes for the name (`${a[0]^}` is the name
/// `a[0]` with the case arm).
pub(super) fn doubled_op(op: u8, next: Option<u8>, quoted: bool) -> Option<ParamOp> {
    let double = next == Some(op);
    match op {
        b'^' => Some(ParamOp::Case(CaseKind::Upper(double))),
        b',' => Some(ParamOp::Case(CaseKind::Lower(double))),
        b'~' => Some(ParamOp::Case(CaseKind::Toggle(double))),
        b'/' => Some(ParamOp::Subst(double, anchor::recognize(next, quoted))),
        _ => None,
    }
}

/// The `@` transform family at the scan position: one table byte after the `@`
/// opens the operator (`@U`/`@u`/`@L` answer the case family's arms, measured
/// equal to `^^`/`^`/`,,`), and any other byte — including nothing — keeps its
/// name reading. The table is the family's whole rule and lives in
/// `transform.rs`; the operator's width is `@` + one byte.
pub(super) fn transform_op(op: u8, next: Option<u8>) -> Option<ParamOp> {
    transform::op_at(op, next)
}

/// `#`/`%` with the doubled byte as the long form (`##`, `%%`).
pub(super) fn pattern_op(op: u8, longest: bool) -> ParamOp {
    match (op, longest) {
        (b'#', false) => ParamOp::ShortestPrefix,
        (b'#', true) => ParamOp::LongestPrefix,
        (b'%', false) => ParamOp::ShortestSuffix,
        _ => ParamOp::LongestSuffix,
    }
}
