// mutants: --include-test fdshell --include-test arith --include-test set_opts
//! `$((…))` arithmetic expansion: a small lex → parse → eval pipeline that
//! runs in-process during the substitution pass (no child, no `unsafe`).

mod ast;
mod binop;
mod elem;
mod eval;
mod expand;
mod expand_brace;
mod expand_special;
mod expr;
mod fold;
mod lex;
mod lex_name;
mod lex_num;
mod lex_op;
mod op;
mod parse;
mod pow;
mod primary;
mod subscript;
mod var;

use core::fmt::Write;
use error_stack::{Report, ResultExt, bail};
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::error::resolve::ResolveError;
use crate::state::ShellState;

/// Evaluate the body of a `$((…))` word, replacing it with the decimal result.
/// `$(…)` and nested `$((…))` in the body are expanded first (bash's model).
/// This is the raw-text entry: a `\<newline>` pair is folded **before**
/// `expand_body`, so a pair in the script text joins (`1\<NL>2` is 12) while
/// a pair spliced in by a substitution afterwards stays literal bytes.
pub(crate) fn eval(body: &[u8], cell: &ForkCell<ShellState>) -> Result<i64, Report<ResolveError>> {
    let folded = fold::fold_pairs(body);
    eval_expanded(&folded, cell, true, false)
}

/// The `$((…))` word entry: its paren scan starts on the second `(` and ends
/// at the first of the two closing `)`s, so the scanned body carries that
/// wrapper pair — an empty `$(( ))` (or one spliced to empty) expands to a
/// bare `( )` that is bash's empty-expression `0`. The other arithmetic
/// surfaces call the unwrapped entries, where a written `( )` stays a
/// syntax error.
pub(crate) fn eval_wrapped(
    body: &[u8],
    cell: &ForkCell<ShellState>,
) -> Result<i64, Report<ResolveError>> {
    let folded = fold::fold_pairs(body);
    eval_expanded(&folded, cell, true, true)
}

/// The no-fold entry for already-substituted words (`let`): `$(…)` and
/// nested `$((…))` are expanded first, but a `\<newline>` pair is **not**
/// folded — in data bash has already tokenized (a single-quoted `let` word,
/// a variable's value) a surviving pair is literal bytes and must stay a
/// syntax error. Nested `$((…))` re-enter this entry, so a pair inside
/// one stays literal too; the fold choice is threaded through
/// `expand_body` rather than re-entering the folding `eval`. `eval_body`
/// below is the same pipeline without the expansion, for the recursive
/// `eval_var` and `[[ … ]]` intcmp paths.
pub(crate) fn eval_no_fold(
    body: &[u8],
    cell: &ForkCell<ShellState>,
) -> Result<i64, Report<ResolveError>> {
    eval_expanded(body, cell, false, false)
}

fn eval_expanded(
    body: &[u8],
    cell: &ForkCell<ShellState>,
    fold: bool,
    wrapped: bool,
) -> Result<i64, Report<ResolveError>> {
    let expanded = expand::expand_body(body, cell, fold)?;
    // Only the `$((…))` scan wrapper can be the empty body; a written `( )`
    // on `let`, `((…))`, the arithmetic `for` or substring stays a syntax
    // error, and `$(( ( ) ))` expands to `( ( ) )` which keeps its error too.
    if wrapped && is_empty_wrapper(&expanded) {
        return Ok(0);
    }
    eval_body(&expanded, cell, 0)
}

/// The wrapped expanded body is exactly one `(` … `)` pair with only
/// whitespace between the parens (the `$((…))` scan's wrapper around an
/// empty body).
fn is_empty_wrapper(expanded: &[u8]) -> bool {
    let mut bytes = expanded
        .iter()
        .copied()
        .filter(|c| !matches!(c, b' ' | b'\t' | b'\n' | b'\r'));
    matches!(
        (bytes.next(), bytes.next(), bytes.next()),
        (Some(b'('), Some(b')'), None)
    )
}

/// Recursive entry: re-evaluate a variable's value as an expression; `depth`
/// is the shared evaluation nesting — the variable-reference chain (capped to
/// catch `x=x`) and the parse/eval recursion, both via `depth.rs`.
pub(crate) fn eval_body(
    body: &[u8],
    cell: &ForkCell<ShellState>,
    depth: u32,
) -> Result<i64, Report<ResolveError>> {
    let toks = lex::lex(body)?;
    // An empty token list (a whitespace-only body, or one spliced to
    // empty) is bash's empty-expression rule: 0, with no report.
    if toks.is_empty() {
        return Ok(0);
    }
    let (ast, trailing) = parse::parse(&toks, depth)?;
    // Evaluate the complete prefix first — its side effects stand — and
    // only then report trailing tokens; an evaluation error (division by
    // zero, nounset) wins over the trailing check.
    let value = eval::eval_ast(&ast, cell, depth)?;
    if trailing {
        bail!(ResolveError::ArithSyntax);
    }
    Ok(value)
}

/// Render a value as its decimal text.
pub(crate) fn render(value: i64) -> Result<ShortCStr, Report<ResolveError>> {
    let mut out = ShortCStr::new();
    core::write!(out, "{value}").change_context(ResolveError::Never)?;
    Ok(out)
}

#[cfg(test)]
mod tests;
