// mutants: -C --lib -C --test -C envvars -- -E 'binary(envvars)'

//! `export [NAME[=value] …]` — the declaration surface. Each operand's **value**
//! runs the assignment substitution pass (`substitute_arg`, `Join::Text`: no
//! re-splitting, no globbing) and is traced like any shell assignment, so
//! `export x="$(echo OUT)"` stores `OUT` exactly as a plain assignment does
//! (task #667), and its **name** runs the same pass on the word's own mask prefix
//! (task #632 R3, the `local` rule extended), so `export "$n"` names `x`. A bare
//! `NAME` carries no value to expand. The consumed words travel back expanded
//! (task #712), so `$_` is bash's `x=hi` for `export x=$v`.

pub(crate) mod expand;

use alloc::vec::Vec;
use error_stack::{Report, ResultExt};

use crate::error::cmd::CmdError;
use crate::parse::CommandLine;
use crate::state::ShellState;
use sys::fork_cell::ForkCell;
use sys::{ImportedStr, ScriptText, ShortCStr};

/// The whole operand list, expanded — the `export` surface's call of [`expand`].
fn expand_words(
    cmdline: &CommandLine,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<(ShortCStr, Option<ImportedStr>)>, Report<CmdError>> {
    expand::expand_from(cmdline, 0, text, cell)
}

pub(crate) fn run_export(
    line: &[u8],
    cmdline: &CommandLine,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Option<Vec<ShortCStr>>, Report<CmdError>> {
    super::validation::validate_intercept(line, "export", cmdline)?;
    // The expansion re-borrows the `ForkCell` — the substitution forks, and
    // `assign_origin` reads state — so it runs **before** the state borrow, never
    // across it (LESSONS: "Never hold a ForkCell borrow across a recursive call
    // that re-borrows"; the `run_local`/`run_hash` shape).
    let words = expand_words(cmdline, text, cell)?;
    // bash's `$_` is the last argument **after** expansion (task #712): the
    // consumed words rebuilt from their expanded values.
    let consumed: Vec<ShortCStr> = words
        .iter()
        .map(|(name, value)| crate::exports::named(name, value.as_ref()))
        .collect();
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    let rejected =
        crate::exports::handle_export(&words, &mut state).change_context(CmdError::ExportName)?;
    // bash answers 1 for a call whose operand it rejected, and 0 otherwise
    // (task #166); the script keeps running either way.
    state.set_last_exit(if rejected { 1 } else { 0 });
    Ok(Some(consumed))
}
