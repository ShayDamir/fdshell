//! Evaluator for parsed `test` expressions. Logical nodes evaluate **both**
//! children (bash's `test` reports an error from either side of `-a`/`-o`,
//! never short-circuiting); each primary is a registry row, and this file
//! looks the row up, calls its mechanism, and converts the bool answer to a
//! status.

// mutants: -C --lib -C --test -C test -- -E 'test(/^child::test::/) | binary(test)'

use crate::state::ShellState;
use builtins::error::BuiltinError;
use core::ffi::CStr;
use error_stack::Report;
use sys::ShortCStr;

use super::super::fdsize;
use super::super::registry;
use super::Expr;

pub(super) fn eval(
    ast: &Expr,
    expr: &[&CStr],
    orig: &[ShortCStr],
    state: &ShellState,
) -> Result<i32, Report<BuiltinError>> {
    match ast {
        Expr::Single(i) => {
            let s = operand(expr, *i)?;
            Ok(usize::from(s.to_bytes().is_empty()) as i32)
        }
        Expr::Unary { op, arg } => unary(expr, orig, *op, *arg, state),
        Expr::Binary { lhs, op, rhs } => binary(expr, orig, *lhs, *op, *rhs, state),
        Expr::Not(e) => Ok(usize::from(eval(e, expr, orig, state)? == 0) as i32),
        Expr::And(a, b) => {
            let l = eval(a, expr, orig, state)?;
            let r = eval(b, expr, orig, state)?;
            Ok(usize::from(l != 0 || r != 0) as i32)
        }
        Expr::Or(a, b) => {
            let l = eval(a, expr, orig, state)?;
            let r = eval(b, expr, orig, state)?;
            Ok(usize::from(l != 0 && r != 0) as i32)
        }
    }
}

/// The token at `i`; the parser validated every index it produced.
fn operand<'a>(expr: &'a [&'a CStr], i: usize) -> Result<&'a CStr, Report<BuiltinError>> {
    Ok(expr.get(i).copied().ok_or(BuiltinError::Never)?)
}

/// A registry answer is a bool; `test` reports it as a status.
fn status(ok: bool) -> i32 {
    usize::from(!ok) as i32
}

fn unary(
    expr: &[&CStr],
    orig: &[ShortCStr],
    op_idx: usize,
    arg_idx: usize,
    state: &ShellState,
) -> Result<i32, Report<BuiltinError>> {
    let (op, arg) = (operand(expr, op_idx)?, operand(expr, arg_idx)?);
    let ob = op.to_bytes();
    // The `-fdsize±N` prefix family stays outside the table (see `registry`);
    // its gate and dispatch share `fdsize::parse`, so they cannot drift.
    if let Some(spec) = fdsize::parse(ob) {
        return fdsize::test(spec, arg, orig.get(arg_idx), state);
    }
    let row = registry::lookup_unary(ob).ok_or(BuiltinError::Never)?;
    Ok(status((row.mechanism)(ob, arg, orig.get(arg_idx), state)?))
}

fn binary(
    expr: &[&CStr],
    orig: &[ShortCStr],
    lhs: usize,
    op: usize,
    rhs: usize,
    state: &ShellState,
) -> Result<i32, Report<BuiltinError>> {
    let (l, o, r) = (operand(expr, lhs)?, operand(expr, op)?, operand(expr, rhs)?);
    let row = registry::lookup_binary(o.to_bytes()).ok_or(BuiltinError::Never)?;
    Ok(status((row.mechanism)(
        l,
        orig.get(lhs),
        o.to_bytes(),
        r,
        orig.get(rhs),
        state,
    )?))
}
