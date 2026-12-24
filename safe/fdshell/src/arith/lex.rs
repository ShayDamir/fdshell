// mutants: -C --lib -C --test -C arith -C --test -C set_opts -- -E 'test(/^arith::/) | binary(arith) | binary(set_opts)'
//! Lexer for `$((…))` bodies: whitespace, numbers, names, `$$`/`$!`, `$name`,
//! parens and operators.

use alloc::borrow::Cow;
use alloc::vec::Vec;
use error_stack::{Report, bail};
use sys::ShortCStr;

use super::lex_name::{lex_dollar, lex_name};
use super::lex_num::lex_number;
use super::lex_op::lex_op;
use super::op::Op;
use crate::error::resolve::ResolveError;

/// One token of an arithmetic expression.
#[derive(Clone)]
pub(crate) enum Tok {
    Num(i64),
    Name(ShortCStr),
    Pid,
    LastBg,
    Op(Op),
    LParen,
    RParen,
}

pub(crate) fn lex(body: &[u8]) -> Result<Vec<Tok>, Report<ResolveError>> {
    let body = fold_pairs(body);
    let mut toks = Vec::new();
    let mut i = 0usize;
    while let Some(&c) = body.get(i) {
        i = lex_one(c, &body, i, &mut toks)?;
    }
    Ok(toks)
}

/// Drop every `\<newline>` pair from the body: bash removes pairs before
/// tokenizing, so a pair inside an arithmetic body joins the text (`1\<NL>2`
/// is the number 12, `x\<NL>y` the name `xy`) instead of reaching the lexer
/// as a stray backslash. A `\` not followed by a newline stays word bytes
/// and errors as before. Bodies without a `\` are borrowed untouched.
fn fold_pairs<'a>(body: &'a [u8]) -> Cow<'a, [u8]> {
    if !body.contains(&b'\\') {
        return Cow::Borrowed(body);
    }
    let mut out = Vec::with_capacity(body.len());
    let mut i = 0usize;
    while let Some(&c) = body.get(i) {
        if c == b'\\' && body.get(i + 1) == Some(&b'\n') {
            i += 2;
            continue;
        }
        out.push(c);
        i += 1;
    }
    Cow::Owned(out)
}

/// Lex one token starting at `i` (where `body.get(i) == c`); returns the next index.
fn lex_one(
    c: u8,
    body: &[u8],
    i: usize,
    toks: &mut Vec<Tok>,
) -> Result<usize, Report<ResolveError>> {
    if matches!(c, b' ' | b'\t' | b'\n' | b'\r') {
        return Ok(i + 1);
    }
    if c.is_ascii_digit() {
        return lex_number(body, i, toks);
    }
    if c.is_ascii_alphabetic() || c == b'_' {
        return lex_name(body, i, toks);
    }
    if c == b'$' {
        return lex_dollar(body, i, toks);
    }
    if c == b'(' {
        toks.push(Tok::LParen);
        return Ok(i + 1);
    }
    if c == b')' {
        toks.push(Tok::RParen);
        return Ok(i + 1);
    }
    // A name before `++`/`--` makes it a postfix increment/decrement.
    let prev_name = matches!(toks.last(), Some(Tok::Name(_)));
    match lex_op(body, i, prev_name) {
        Some((op, len)) => {
            toks.push(Tok::Op(op));
            Ok(i + len)
        }
        None => bail!(ResolveError::ArithSyntax),
    }
}
