//! `set`'s operand assignment: the words behind the option words become `$1..`,
//! leaving `$0` alone (LESSONS.md: "Positional parameters: the deque is `$1..$N`,
//! and `$0` is a separate parameter"). Every operand form — `set -- a b`,
//! `set -e foo`, a bare word — runs the same pipeline as `set --` used to, so a
//! quoted tilde prefix stays literal (task #281) and the operands are expanded,
//! IFS-split and globbed.
//!
//! `$_` is **not** stored here: the driver hands the expanded list to
//! [`super::last_arg_frame`], which applies the one rule to every form.

// mutants: -C --lib -C --test -C last_arg -C --test -C set_cmd -- -E 'test(/^intercept::set_positional::/) | binary(last_arg) | binary(set_cmd)'

use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use sys::ScriptText;
use sys::fork_cell::ForkCell;
use sys::{ImportedStr, ShortCStr, Trace};

use crate::error::cmd::CmdError;
use crate::state::ShellState;

/// Replace `$1..` with the expanded words from `from` on (`$0` survives, as in
/// bash; an empty slice clears the deque, as a bare `set --` does), and hand
/// back the whole expanded list so the `$_` frame reports its last word. `None`
/// is a form with no operands: the positionals stay as they are.
pub(super) fn assign(
    cmdline: &crate::parse::CommandLine,
    from: Option<usize>,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Option<Vec<ShortCStr>>, Report<CmdError>> {
    let Some(from) = from else {
        return Ok(None);
    };
    let consumed = crate::substitute::substitute_args(
        &cmdline.args,
        &cmdline.args_mask,
        &cmdline.args_span,
        &cmdline.args_quoted,
        cell,
    )
    .change_context(CmdError::Resolve)?;
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    let positional = consumed
        .get(from..)
        .unwrap_or(&[])
        .iter()
        .map(|s| ImportedStr::new(s.clone(), Trace::at(text.start, text.origin.clone())))
        .collect();
    state.set_positional(positional);
    Ok(Some(consumed))
}
