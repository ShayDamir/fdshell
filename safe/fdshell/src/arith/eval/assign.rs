// mutants: --include-test fdshell --include-test declare --include-test arith --include-test set_opts
//! Assignment arms: `name op= rhs` and `name[subscript] op= rhs`. A pure
//! assignment never reads its target (bash's nounset exemption); the compound
//! ops read the target before the RHS is evaluated, so an increment in the
//! RHS sees bash's order (`x+=++x` is 3+4 = 7). The subscript, when there is
//! one, is evaluated exactly once, before the target read.

use super::super::ast::{AssOp, Ast};
use super::super::binop;
use super::super::{elem, var};
use super::eval_ast;
use crate::error::resolve::ResolveError;
use crate::state::ShellState;
use error_stack::Report;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

/// An arithmetic evaluation result.
type E = Result<i64, Report<ResolveError>>;

pub(super) fn assign(
    ass: AssOp,
    name: &ShortCStr,
    rhs: &Ast,
    cell: &ForkCell<ShellState>,
    depth: u32,
) -> E {
    let cur = match ass {
        AssOp::Set => 0,
        _ => var::eval_var(name, cell, depth)?,
    };
    let rhs_v = eval_ast(rhs, cell, depth + 1)?;
    let value = binop::apply(ass, cur, rhs_v)?;
    let stored = var::set_var(name, value, cell)?;
    Ok(if stored { value } else { 0 })
}

pub(super) fn assign_elem(
    ass: AssOp,
    name: &ShortCStr,
    sub: &Ast,
    rhs: &Ast,
    cell: &ForkCell<ShellState>,
    depth: u32,
) -> E {
    let index = eval_ast(sub, cell, depth + 1)?;
    let cur = match ass {
        AssOp::Set => 0,
        _ => elem::eval_elem_index(name, index, cell, depth)?,
    };
    let rhs_v = eval_ast(rhs, cell, depth + 1)?;
    let value = binop::apply(ass, cur, rhs_v)?;
    let stored = elem::set_elem(name, index, value, cell)?;
    Ok(if stored { value } else { 0 })
}
