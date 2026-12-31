// mutants: --test-lib

//! The **primary** level of the `[[ … ]]` grammar, extracted from
//! `bracket/parse.rs` for the line budget the way `child/test/expr/parse.rs`
//! splits its own: `( … )`, the unary form, `ARG OP ARG` and the single word.
//! An operator word in this position is the malformed expression — a binary
//! operator cannot start an expression, and `&&`/`)` cannot either.

use error_stack::{Report, bail};

use crate::bracket::lex::Item;
use crate::bracket::parse::{PATTERN, next, op_at};
use crate::child::test::registry;
use crate::error::cmd::CmdError;

use alloc::vec::Vec;

use super::{Node, parse_or, push};

pub(super) fn parse_primary(
    items: &[Item],
    arena: &mut Vec<Node>,
    pos: &mut usize,
    depth: u32,
) -> Result<usize, Report<CmdError>> {
    if op_at(items, *pos) == Some(b"(") {
        // Entering a group is the nesting level the parent's guard counts; the
        // carrier is `saturating_add` for the reason `parse_not` states.
        return group(items, arena, pos, depth.saturating_add(1));
    }
    if !matches!(items.get(*pos), Some(Item::Word(_))) {
        bail!(CmdError::BracketUsage);
    }
    let lhs = next(items, pos)?;
    if is_unary(items, lhs) {
        return Ok(push(
            arena,
            Node::Unary {
                op: lhs,
                arg: operand(items, pos)?,
            },
        ));
    }
    if is_binary(items, lhs) {
        // A binary operator cannot start an expression.
        bail!(CmdError::BracketUsage);
    }
    if is_binary(items, *pos) {
        // A word followed by a binary operator is `ARG OP ARG`.
        let (op, rhs) = (next(items, pos)?, operand(items, pos)?);
        return Ok(push(arena, Node::Binary { lhs, op, rhs }));
    }
    Ok(push(arena, Node::Single(lhs)))
}

fn group(
    items: &[Item],
    arena: &mut Vec<Node>,
    pos: &mut usize,
    depth: u32,
) -> Result<usize, Report<CmdError>> {
    next(items, pos)?;
    let inner = parse_or(items, arena, pos, depth)?;
    if op_at(items, *pos) != Some(b")") {
        bail!(CmdError::BracketUsage);
    }
    next(items, pos)?;
    Ok(inner)
}

/// A unary primary: a registry row. The `-fdsize±N` prefix family is a
/// `test`-only extension, so it is no primary here.
fn is_unary(items: &[Item], pos: usize) -> bool {
    word_at(items, pos).is_some_and(|op| registry::lookup_unary(op).is_some())
}

/// A binary primary: a pattern operator or a registry row, written as an
/// operator word (`==`) or an operand word (`-eq`).
fn is_binary(items: &[Item], pos: usize) -> bool {
    let op = op_at(items, pos).or_else(|| word_at(items, pos));
    op.is_some_and(|op| PATTERN.contains(&op) || registry::lookup_binary(op).is_some())
}

/// The bytes of the operand word at `pos`, for a registry lookup. A **pattern**
/// operator spelling is not one: `=`, `==`, `!=` and `=~` are operators only as
/// operator words, so a quoted `"=="` is an operand and the expression is the
/// malformed one (bash: syntax error, measured). The gate matters now `=~`
/// matches — a live match here would be a divergence bash refuses (task #756).
fn word_at(items: &[Item], pos: usize) -> Option<&[u8]> {
    match items.get(pos) {
        Some(Item::Word(token)) => token.word.as_bytes().ok().filter(|w| !PATTERN.contains(w)),
        _ => None,
    }
}

/// The index of the operand at `pos`: an operator word where bash wants an
/// operand is the malformed expression.
fn operand(items: &[Item], pos: &mut usize) -> Result<usize, Report<CmdError>> {
    if !matches!(items.get(*pos), Some(Item::Word(_))) {
        bail!(CmdError::BracketUsage);
    }
    next(items, pos)
}
