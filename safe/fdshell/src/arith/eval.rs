// mutants: -C --lib -C --test -C declare -C --test -C arith -C --test -C set_opts -- -E 'test(/^arith::/) | binary(arith) | binary(declare) | binary(set_opts)'
//! AST evaluation: wrapping arithmetic, short-circuiting `&&`/`||` and the
//! ternary, `++`/`--` side effects, the comma operator, and variable
//! resolution in `var.rs`.

use error_stack::Report;

use super::ast::{AssOp, Ast};
use super::binop;
use super::op::Op;
use super::var;
use crate::depth::guarded;
use crate::error::resolve::ResolveError;
use crate::state::ShellState;
use sys::fork_cell::ForkCell;

mod short;
mod update;

/// An arithmetic evaluation result.
type E = Result<i64, Report<ResolveError>>;

/// The AST walk's entry; this is where the shared cap (`depth.rs`) bites, so a
/// tree as deep as the data that built it reports instead of overflowing the
/// stack. Every child is evaluated one level deeper than its parent.
pub(crate) fn eval_ast(node: &Ast, cell: &ForkCell<ShellState>, depth: u32) -> E {
    guarded(depth, ResolveError::ArithTooDeep, || {
        eval_node(node, cell, depth)
    })
}

fn eval_node(node: &Ast, cell: &ForkCell<ShellState>, depth: u32) -> E {
    match node {
        Ast::Lit(n) => Ok(*n),
        Ast::Pid => {
            let state = crate::substitute::borrow_state(cell)?;
            Ok(i64::from(state.shell_pid.as_raw()))
        }
        Ast::LastBg => {
            let state = crate::substitute::borrow_state(cell)?;
            Ok(state.last_bg_pid.map_or(0, |pid| i64::from(pid.as_raw())))
        }
        Ast::Var(name) => var::eval_var(name, cell, depth),
        Ast::Neg(a) => Ok(eval_ast(a, cell, depth + 1)?.wrapping_neg()),
        Ast::Pos(a) => eval_ast(a, cell, depth + 1),
        Ast::Not(a) => Ok(i64::from(eval_ast(a, cell, depth + 1)? == 0)),
        Ast::BitNot(a) => Ok(!eval_ast(a, cell, depth + 1)?),
        Ast::PreInc(a) => update::update(a, 1, true, cell, depth + 1),
        Ast::PostInc(a) => update::update(a, 1, false, cell, depth + 1),
        Ast::PreDec(a) => update::update(a, -1, true, cell, depth + 1),
        Ast::PostDec(a) => update::update(a, -1, false, cell, depth + 1),
        // The comma evaluates its left operand for the side effect only and
        // yields the right operand; the left-to-right order is the same as `Bin`.
        Ast::Comma(l, r) => {
            eval_ast(l, cell, depth + 1)?;
            eval_ast(r, cell, depth + 1)
        }
        // `&&`/`||` are boolean like in C: the result is 0 or 1, not the
        // operand's value (bash: `1&&2` is 1, not 2).
        Ast::Bin(Op::AndAnd, l, r) => short::short_circuit(Op::AndAnd, l, r, cell, depth + 1),
        Ast::Bin(Op::OrOr, l, r) => short::short_circuit(Op::OrOr, l, r, cell, depth + 1),
        Ast::Bin(op, l, r) => binop::binop(
            *op,
            eval_ast(l, cell, depth + 1)?,
            eval_ast(r, cell, depth + 1)?,
        ),
        Ast::Tern(c, t, e) => {
            if eval_ast(c, cell, depth + 1)? != 0 {
                eval_ast(t, cell, depth + 1)
            } else {
                eval_ast(e, cell, depth + 1)
            }
        }
        Ast::Assign(ass, name, rhs) => {
            // A pure assignment never reads its target (bash's nounset
            // exemption, `q = 5` on an unset name is fine); the compound ops
            // read the LHS before the RHS is evaluated, so an increment in
            // the RHS sees bash's order (`x+=++x` is 3+4 = 7).
            let cur = match ass {
                AssOp::Set => 0,
                _ => var::eval_var(name, cell, depth)?,
            };
            let rhs_v = eval_ast(rhs, cell, depth + 1)?;
            let value = binop::apply(*ass, cur, rhs_v)?;
            let stored = var::set_var(name, value, cell)?;
            Ok(if stored { value } else { 0 })
        }
    }
}
