//! Array-subscript primaries: `name[subscript]` and its postfix `++`/`--`
//! (task #872). The subscript parses at the comma level, the same entry the
//! paren group uses, so assignments, ternaries, commas and nested `a[a[0]]`
//! inside brackets all work; `a[1++]` fails because `++` after a literal
//! lexes as two `+` tokens.

use alloc::boxed::Box;
use error_stack::bail;
use sys::ShortCStr;

use super::ast::Ast;
use super::expr::{R, peek_op};
use super::lex::Tok;
use super::op::Op;
use super::parse::parse_comma;
use crate::error::resolve::ResolveError;

/// A name primary: `name`, or `name[subscript]` when a `[` follows, then a
/// postfix `++`/`--` (which binds tightest, `a[1]++*2` is `(a[1]++)*2`).
pub(super) fn parse_name(toks: &[Tok], pos: &mut usize, name: ShortCStr, depth: u32) -> R {
    let base = if matches!(toks.get(*pos), Some(Tok::LBracket)) {
        parse_elem(toks, pos, name, depth)?
    } else {
        Ast::Var(name)
    };
    parse_postfix(toks, pos, base)
}

/// `name[subscript]` with the `[` at `*pos`.
fn parse_elem(toks: &[Tok], pos: &mut usize, name: ShortCStr, depth: u32) -> R {
    *pos += 1; // the `[`
    if matches!(toks.get(*pos), Some(Tok::RBracket)) {
        bail!(ResolveError::ArithSyntax);
    }
    let sub = parse_comma(toks, pos, depth + 1)?;
    match toks.get(*pos) {
        Some(Tok::RBracket) => {
            *pos += 1;
            Ok(Ast::Elem(name, Box::new(sub)))
        }
        _ => bail!(ResolveError::ArithSyntax),
    }
}

/// Postfix `++`/`--` on a name or subscript base.
fn parse_postfix(toks: &[Tok], pos: &mut usize, base: Ast) -> R {
    let make: Option<fn(Box<Ast>) -> Ast> = match peek_op(toks, *pos) {
        Some(Op::Incr) => Some(Ast::PostInc),
        Some(Op::Decr) => Some(Ast::PostDec),
        _ => None,
    };
    match make {
        Some(make) => {
            *pos += 1;
            Ok(make(Box::new(base)))
        }
        None => Ok(base),
    }
}
