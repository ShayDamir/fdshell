// mutants: --test-lib

//! The `[[ … ]]` grammar: a recursive descent over the body items, shaped like
//! `child/test/expr/parse.rs` with bash's connectives (`&&`, `||`, `!`, `( )`)
//! in place of `test`'s (`-a`, `-o`), and the primaries read from the **same**
//! registry — so a primary cannot exist on one surface only.
//!
//! Two rules the `test` parser does not have: `-a`/`-o` are not connectives
//! here (bash refuses them, so they stay out of the grammar and reach the
//! "malformed expression" report), and `==`/`!=`/`=`/`=~` are **pattern**
//! operators, matched by the evaluator, not the registry's string equality.

use alloc::vec::Vec;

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
    /// `! EXPR`, by arena index.
    Not(usize),
    /// `EXPR && EXPR`; the right side runs only when the left holds.
    And(usize, usize),
    /// `EXPR || EXPR`; the right side runs only when the left does not.
    Or(usize, usize),
}

/// The result of one parse step: an arena index, or a grammar error.
type ParseResult = Result<usize, Report<CmdError>>;

/// Parse a body: an empty item list is the malformed expression the grammar's
/// own `peek` reports, and a token left unconsumed is one too. The result is
/// the arena of nodes and the index of the root.
pub(crate) fn parse(items: &[Item]) -> Result<(Vec<Node>, usize), Report<CmdError>> {
    let mut pos = 0;
    let mut arena: Vec<Node> = Vec::new();
    let root = parse_or(items, &mut arena, &mut pos, 0)?;
    if items.get(pos).is_some() {
        bail!(CmdError::BracketUsage);
    }
    Ok((arena, root))
}

/// Append `node` to the arena and return its index. Pushes are post-order:
/// children are pushed before their parent, so a child's index is always
/// less than its parent's.
pub(super) fn push(arena: &mut Vec<Node>, node: Node) -> usize {
    arena.push(node);
    arena.len() - 1
}

/// The `or` level's entry, guarded: a nesting depth that arrives as data reports
/// instead of overflowing the stack.
fn parse_or(items: &[Item], arena: &mut Vec<Node>, pos: &mut usize, depth: u32) -> ParseResult {
    guarded(depth, CmdError::NestingTooDeep, || {
        parse_or_at(items, arena, pos, depth)
    })
}

fn parse_or_at(items: &[Item], arena: &mut Vec<Node>, pos: &mut usize, depth: u32) -> ParseResult {
    let mut lhs = parse_and(items, arena, pos, depth)?;
    while op_at(items, *pos) == Some(b"||") {
        *pos += 1;
        let rhs = parse_and(items, arena, pos, depth)?;
        lhs = push(arena, Node::Or(lhs, rhs));
    }
    Ok(lhs)
}

fn parse_and(items: &[Item], arena: &mut Vec<Node>, pos: &mut usize, depth: u32) -> ParseResult {
    let mut lhs = parse_not(items, arena, pos, depth)?;
    while op_at(items, *pos) == Some(b"&&") {
        *pos += 1;
        let rhs = parse_not(items, arena, pos, depth)?;
        lhs = push(arena, Node::And(lhs, rhs));
    }
    Ok(lhs)
}

fn parse_not(items: &[Item], arena: &mut Vec<Node>, pos: &mut usize, depth: u32) -> ParseResult {
    guarded(depth, CmdError::NestingTooDeep, || {
        parse_not_at(items, arena, pos, depth)
    })
}

fn parse_not_at(items: &[Item], arena: &mut Vec<Node>, pos: &mut usize, depth: u32) -> ParseResult {
    if op_at(items, *pos) == Some(b"!") {
        *pos += 1;
        // The depth carrier is `saturating_add`, not `+`: the identity `depth *
        // 1` is invisible to every shallow row, and the cap's own data cannot
        // reach a test's stack (CATCHING_MUTANTS rules 16 and 19).
        let child = parse_not(items, arena, pos, depth.saturating_add(1))?;
        return Ok(push(arena, Node::Not(child)));
    }
    parse_primary(items, arena, pos, depth)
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
