// mutants: --test-lib

//! Evaluator for a parsed `[[ … ]]` expression: the walk over the AST. The
//! connectives short-circuit (bash never runs the right side of
//! `[[ "" && $(f) ]]`), and every primary is a registry row looked up by its
//! bytes — the same rows `test`/`[` reads — with the pattern operators
//! ([`primary`]) and the integer comparisons ([`intcmp`]) intercepted first.

use error_stack::{Report, ResultExt, bail};
use hashbrown::HashMap;

use crate::bracket::lex::Item;
use crate::bracket::lex::Item::{Op, Word};
use crate::bracket::parse::Node;
use crate::error::cmd::CmdError;
use crate::state::ShellState;
use sys::ExportedFd;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use super::expand::{self, Operand};

mod intcmp;
mod primary;
mod regex;

/// Evaluate a parsed body to its truth value.
pub(crate) fn eval(
    arena: &[Node],
    root: usize,
    items: &[Item],
    cache: &mut HashMap<ShortCStr, ExportedFd>,
    cell: &ForkCell<ShellState>,
) -> Result<bool, Report<CmdError>> {
    let node = arena.get(root).ok_or(Report::new(CmdError::Never))?;
    match node {
        Node::Single(i) => Ok(!operand(items, *i, cache, cell)?
            .value
            .as_ref()
            .to_bytes()
            .is_empty()),
        Node::Unary { op, arg } => primary::unary(items, *op, *arg, cache, cell),
        Node::Binary { lhs, op, rhs } => primary::binary(items, *lhs, *op, *rhs, cache, cell),
        Node::Not(child) => Ok(!eval(arena, *child, items, cache, cell)?),
        Node::And(l, r) => {
            Ok(eval(arena, *l, items, cache, cell)? && eval(arena, *r, items, cache, cell)?)
        }
        Node::Or(l, r) => {
            Ok(eval(arena, *l, items, cache, cell)? || eval(arena, *r, items, cache, cell)?)
        }
    }
}

/// The operand at `i`, expanded (the parser proved `i` is an operand word).
pub(super) fn operand(
    items: &[Item],
    i: usize,
    cache: &mut HashMap<ShortCStr, ExportedFd>,
    cell: &ForkCell<ShellState>,
) -> Result<Operand, Report<CmdError>> {
    expand::operand(
        items.get(i).ok_or(Report::new(CmdError::Never))?,
        cache,
        cell,
    )
    .change_context(CmdError::Resolve)
}

/// The bytes of the operator at `i`: an operator word as the lexer spelled it,
/// or an operand word the registry owns (`-eq`).
pub(super) fn op_bytes(items: &[Item], i: usize) -> Result<&[u8], Report<CmdError>> {
    match items.get(i) {
        Some(Op(op)) => Ok(op),
        Some(Word(token)) => token.word.as_bytes().change_context(CmdError::Never),
        None => bail!(CmdError::Never),
    }
}
