// mutants: -C --lib -- -E 'test(/^bracket::/) | test(/^tests::bracket::/)'

//! The `[[ … ]]` grammar: a recursive descent over the body items, shaped like
//! `child/test/expr/parse.rs` with bash's connectives (`&&`, `||`, `!`, `( )`)
//! in place of `test`'s (`-a`, `-o`), and the primaries read from the **same**
//! registry — so a primary cannot exist on one surface only.
//!
//! Two rules the `test` parser does not have: `-a`/`-o` are not connectives
//! here (bash refuses them, so they stay out of the grammar and reach the
//! "malformed expression" report), and `==`/`!=`/`=`/`=~` are **pattern**
//! operators, matched by the evaluator, not the registry's string equality.

use alloc::boxed::Box;

use error_stack::{Report, bail};

use crate::bracket::lex::Item;
use crate::depth::guarded;
use crate::error::cmd::CmdError;

mod primary;

use primary::parse_primary;

/// The pattern operators: intercepted before the registry lookup (in `eval`),
/// so `=`/`==` match a pattern here where `test` compares strings.
pub(crate) const PATTERN: &[&[u8]] = &[b"==", b"!=", b"=", b"=~"];

/// A parsed `[[ … ]]` expression; every operand position is an item index.
pub(crate) enum Node {
    /// A single string: true iff non-empty.
    Single(usize),
    /// `OP ARG`: a unary registry primary.
    Unary { op: usize, arg: usize },
    /// `ARG OP ARG`: a binary primary — a pattern operator or a registry row.
    Binary { lhs: usize, op: usize, rhs: usize },
    /// `! EXPR`.
    Not(Box<Node>),
    /// `EXPR && EXPR`; the right side runs only when the left holds.
    And(Box<Node>, Box<Node>),
    /// `EXPR || EXPR`; the right side runs only when the left does not.
    Or(Box<Node>, Box<Node>),
}

/// Parse a body: an empty item list is the malformed expression the grammar's
/// own `peek` reports, and a token left unconsumed is one too.
pub(crate) fn parse(items: &[Item]) -> Result<Node, Report<CmdError>> {
    let mut pos = 0;
    let ast = parse_or(items, &mut pos, 0)?;
    if items.get(pos).is_some() {
        bail!(CmdError::BracketUsage);
    }
    Ok(ast)
}

/// The `or` level's entry, guarded: a nesting depth that arrives as data reports
/// instead of overflowing the stack.
fn parse_or(items: &[Item], pos: &mut usize, depth: u32) -> Result<Node, Report<CmdError>> {
    guarded(depth, CmdError::NestingTooDeep, || {
        parse_or_at(items, pos, depth)
    })
}

fn parse_or_at(items: &[Item], pos: &mut usize, depth: u32) -> Result<Node, Report<CmdError>> {
    let mut lhs = parse_and(items, pos, depth)?;
    while op_at(items, *pos) == Some(b"||") {
        *pos += 1;
        let rhs = parse_and(items, pos, depth)?;
        lhs = Node::Or(Box::new(lhs), Box::new(rhs));
    }
    Ok(lhs)
}

fn parse_and(items: &[Item], pos: &mut usize, depth: u32) -> Result<Node, Report<CmdError>> {
    let mut lhs = parse_not(items, pos, depth)?;
    while op_at(items, *pos) == Some(b"&&") {
        *pos += 1;
        let rhs = parse_not(items, pos, depth)?;
        lhs = Node::And(Box::new(lhs), Box::new(rhs));
    }
    Ok(lhs)
}

fn parse_not(items: &[Item], pos: &mut usize, depth: u32) -> Result<Node, Report<CmdError>> {
    guarded(depth, CmdError::NestingTooDeep, || {
        parse_not_at(items, pos, depth)
    })
}

fn parse_not_at(items: &[Item], pos: &mut usize, depth: u32) -> Result<Node, Report<CmdError>> {
    if op_at(items, *pos) == Some(b"!") {
        *pos += 1;
        // The depth carrier is `saturating_add`, not `+`: the identity `depth *
        // 1` is invisible to every shallow row, and the cap's own data cannot
        // reach a test's stack (CATCHING_MUTANTS rules 16 and 19).
        return Ok(Node::Not(Box::new(parse_not(
            items,
            pos,
            depth.saturating_add(1),
        )?)));
    }
    parse_primary(items, pos, depth)
}

/// The operator word at `pos`, if the item there is one.
pub(super) fn op_at(items: &[Item], pos: usize) -> Option<&'static [u8]> {
    match items.get(pos) {
        Some(Item::Op(op)) => Some(op),
        _ => None,
    }
}

/// Consume the item at `pos` and return its index; every caller checked it.
pub(super) fn next(items: &[Item], pos: &mut usize) -> Result<usize, Report<CmdError>> {
    let i = *pos;
    if items.get(i).is_none() {
        bail!(CmdError::BracketUsage);
    }
    *pos += 1;
    Ok(i)
}
