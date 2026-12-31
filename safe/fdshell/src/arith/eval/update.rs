// mutants: --include-test fdshell --include-test declare --include-test arith --include-test set_opts
//! The `++`/`--` side effect; the `eval` walk calls it on variable operands.

use super::super::ast::Ast;
use super::super::{elem, var};
use crate::error::resolve::ResolveError;
use crate::state::ShellState;
use error_stack::Report;
use sys::fork_cell::ForkCell;

/// An arithmetic evaluation result.
type E = Result<i64, Report<ResolveError>>;

/// `++`/`--` on an operand: evaluate it, and write the new value back when the
/// operand is a variable or an array element. `pre` yields the new value,
/// `post` the old one. A non-variable operand is just evaluated with no side
/// effect, which is bash's rule (`++1` is `1`, `++(1+2)` is `3`).
pub(super) fn update(
    operand: &Ast,
    delta: i64,
    pre: bool,
    cell: &ForkCell<ShellState>,
    depth: u32,
) -> E {
    // An element operand evaluates its subscript exactly once, then reads
    // and writes by the key it answers.
    if let Ast::Elem(name, sub) = operand {
        let index = super::eval_ast(sub, cell, depth + 1)?;
        let old = elem::eval_elem_index(name, index, cell, depth)?;
        let new = old.wrapping_add(delta);
        return finish(elem::set_elem(name, index, new, cell)?, old, new, pre);
    }
    let old = super::eval_ast(operand, cell, depth)?;
    let mut stored = true;
    if let Ast::Var(name) = operand {
        stored = var::set_var(name, old.wrapping_add(delta), cell)?;
    }
    finish(stored, old, old.wrapping_add(delta), pre)
}

/// The answer rule shared by the variable and element writes: the new value
/// for a prefix, the old one for a postfix, `0` when the write was refused.
fn finish(stored: bool, old: i64, new: i64, pre: bool) -> E {
    Ok(if stored && pre {
        new
    } else if stored {
        old
    } else {
        0
    })
}
