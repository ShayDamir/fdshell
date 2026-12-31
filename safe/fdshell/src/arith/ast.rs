// mutants: --include-test fdshell --include-test arith --include-test set_opts
use alloc::boxed::Box;
use sys::ShortCStr;

use super::op::Op;

/// Compound-assignment operations of `Assign` AST nodes.
#[derive(Clone, Copy)]
pub(crate) enum AssOp {
    Set,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    And,
    Or,
    Xor,
    Shl,
    Shr,
}

/// One node of a `$((…))` expression.
#[derive(Clone)]
pub(crate) enum Ast {
    Lit(i64),
    Var(ShortCStr),
    Pid,
    LastBg,
    Neg(Box<Ast>),
    Pos(Box<Ast>),
    Not(Box<Ast>),
    BitNot(Box<Ast>),
    Bin(Op, Box<Ast>, Box<Ast>),
    Tern(Box<Ast>, Box<Ast>, Box<Ast>),
    Assign(AssOp, ShortCStr, Box<Ast>),
    /// `name[subscript]` — the subscript is a full arithmetic expression.
    Elem(ShortCStr, Box<Ast>),
    /// `name[subscript] op= rhs`: subscript, then right-hand side.
    ElemAssign(AssOp, ShortCStr, Box<Ast>, Box<Ast>),
    PreInc(Box<Ast>),
    PostInc(Box<Ast>),
    PreDec(Box<Ast>),
    PostDec(Box<Ast>),
    Comma(Box<Ast>, Box<Ast>),
}
