// mutants: --include-test fdshell --include-test cmd_subst --include-test arith
//! `$(…)` in the substitution pass: `$(cmd)` runs a child and captures its
//! output; `$((expr))` is evaluated in-process as an arithmetic expression.

use alloc::vec::Vec;
use error_stack::{Report, ResultExt, bail};
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use super::mask::{push_captured, push_expanded};
use crate::error::resolve::ResolveError;
use crate::mask::MaskBit;
use crate::paren_scan::scan_paren_body;
use crate::state::ShellState;

/// The caller consumed `$` and the first `(`; this handles the rest.
pub(super) fn handle_dollar_paren(
    peek: &mut super::mask::Counting<'_>,
    cell: &ForkCell<ShellState>,
    out: &mut ShortCStr,
    out_mask: &mut Vec<MaskBit>,
    quoted: bool,
) -> Result<(), Report<ResolveError>> {
    if peek.peek() == Some(&b'(') {
        return arith_body(peek, cell, out, out_mask, quoted);
    }
    let inner = super::paren::read_paren_expr(peek)?;
    let expanded =
        crate::cmd_subst::run_and_capture(&inner, cell).change_context(ResolveError::Resolve)?;
    push_captured(out, out_mask, &expanded, quoted)
}

/// `$((…))`: the body scan starts at depth 2 — the inner `(` and the `)` that
/// re-enters depth 2 stay inside the body as its wrapper pair, which
/// `eval_wrapped` recognizes when the body is empty.
fn arith_body(
    peek: &mut super::mask::Counting<'_>,
    cell: &ForkCell<ShellState>,
    out: &mut ShortCStr,
    out_mask: &mut Vec<MaskBit>,
    quoted: bool,
) -> Result<(), Report<ResolveError>> {
    let Some(body) = scan_paren_body(peek, 2) else {
        bail!(ResolveError::UnclosedParen);
    };
    let value = crate::arith::eval_wrapped(&body, cell)?;
    let text = crate::arith::render(value)?;
    // A rendered number is always valid byte content.
    let bytes = text.as_bytes().change_context(ResolveError::Never)?;
    push_expanded(out, out_mask, bytes, quoted)
}
