// mutants: -C --lib -C --test -C envvars -C --test -C xtrace -- -E 'binary(envvars) | binary(xtrace)'

//! `export [NAME[=value] …]` — the declaration surface. Each operand's **value**
//! runs the assignment substitution pass (`substitute_arg`, `Join::Text`: no
//! re-splitting, no globbing) and is traced like any shell assignment, so
//! `export x="$(echo OUT)"` stores `OUT` exactly as a plain assignment does
//! (task #667), and its **name** runs the same pass on the word's own mask prefix
//! (task #632 R3, the `local` rule extended), so `export "$n"` names `x`. A glued
//! `NAME=(…)` region is one operand (task #800). A bare `NAME` carries no value to
//! expand. The consumed words travel back expanded (task #712), so `$_` is bash's
//! `x=hi` for `export x=$v`.

use alloc::vec::Vec;
use error_stack::{Report, ResultExt};

use crate::array_operand::{consumed_word, walk};
use crate::error::cmd::CmdError;
use crate::parse::CommandLine;
use crate::state::ShellState;
use sys::fork_cell::ForkCell;
use sys::{ScriptText, ShortCStr};

pub(crate) mod expand;

pub(crate) fn run_export(
    line: &[u8],
    cmdline: &CommandLine,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Option<Vec<ShortCStr>>, Report<CmdError>> {
    super::validation::validate_intercept_traced(line, "export", cmdline, cell)?;
    // The expansion re-borrows the `ForkCell` — the substitution forks, and
    // `assign_origin` reads state — so it runs **before** the state borrow, never
    // across it (LESSONS: "Never hold a ForkCell borrow across a recursive call
    // that re-borrows"; the `run_local`/`run_hash` shape).
    let operands = walk(cmdline, 0, text, cell)?;
    // bash's `$_` is the last argument **after** expansion (task #712): the
    // consumed words rebuilt from their expanded values.
    let consumed: Vec<ShortCStr> = operands.iter().map(consumed_word).collect();
    crate::xtrace::trace(b"export", &consumed, cell);
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    let rejected = crate::exports::handle_export(&operands, &mut state)
        .change_context(CmdError::ExportName)?;
    // bash answers 1 for a call whose operand it rejected, and 0 otherwise
    // (task #166); the script keeps running either way.
    state.set_last_exit(if rejected { 1 } else { 0 });
    Ok(Some(consumed))
}
