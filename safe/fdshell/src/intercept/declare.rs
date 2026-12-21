// mutants: -C --lib -C --test -C declare -C --test -C local -C --test -C unset -- -E 'test(/^intercept::declare::/) | binary(declare) | binary(local) | binary(unset)'

//! `declare`, `readonly` and `typeset` (task #732) — one handler, three
//! surfaces ([`specs`]), the operand rule of `export` (#667) and the readonly
//! attribute of `state/readonly.rs`.
//!
//! Each operand's **value** runs the assignment substitution pass and its
//! **name** runs the same pass on the word's own mask prefix, so `declare
//! "$n"` names what `n` holds and `declare x="$(echo OUT)"` stores `OUT`
//! exactly as a plain assignment does. The consumed words travel back expanded,
//! so `$_` is bash's `x=1` for `declare x=1`.
//!
//! The status is bash's: 0 when every operand applied, 1 when one was rejected,
//! 2 for an invalid option (the [`crate::optparse`] pair, printed directly). The
//! script keeps running after every one of them, and the violation reports are
//! direct prints, not `Report`s — the posix abort stays with #771.

mod apply;
mod display;
mod forms;
mod list;
mod specs;

use alloc::vec::Vec;

use error_stack::{Report, ResultExt};
use sys::fork_cell::ForkCell;
use sys::{ScriptText, ShortCStr};

use crate::array_operand::{Operand, consumed_word};
use crate::error::cmd::CmdError;
use crate::optparse::{self, Outcome};
use crate::parse::CommandLine;
use crate::state::ShellState;

/// The invalid-option status, which bash measures at 2 for all three names.
const USAGE_STATUS: i32 = 2;

pub(crate) fn run(
    line: &[u8],
    cmdline: &CommandLine,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Option<Vec<ShortCStr>>, Report<CmdError>> {
    let command = cmdline.command.as_bytes().change_context(CmdError::Never)?;
    let surface = specs::of(command).ok_or(Report::new(CmdError::Never))?;
    super::validation::validate_intercept(line, surface.name, cmdline)?;
    let raw: Vec<&[u8]> = cmdline
        .args
        .iter()
        .map(|w| w.as_bytes().unwrap_or(&[]))
        .collect();
    let (letters, from) = match optparse::scan(&raw, surface.spec) {
        Outcome::Rejected { letter } => {
            sys::ERR
                .write_all(&optparse::rejected_message(surface.spec, letter))
                .ok();
            let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
            state.set_last_exit(USAGE_STATUS);
            return Ok(Some(Vec::new()));
        }
        Outcome::Accepted {
            letters,
            operands_from,
        } => (letters, operands_from),
    };
    // The expansion re-borrows the `ForkCell`, so it runs before the borrow.
    let operands = crate::array_operand::walk(cmdline, from, text, cell)?;
    let consumed: Vec<ShortCStr> = operands.iter().map(consumed_word).collect();
    let rejected = if operands.is_empty() {
        listing(surface, &letters, cell)?
    } else {
        apply_all(surface, &letters, &operands, cell)?
    };
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    state.set_last_exit(if rejected { 1 } else { 0 });
    Ok(Some(consumed))
}

/// The named operands, applied in order; the answer is whether one was rejected.
/// A `-p` call lists the names it was given — a claimed region contributes its
/// **name**, since the display form assigns nothing.
fn apply_all(
    surface: &specs::Surface,
    letters: &[u8],
    operands: &[Operand],
    cell: &ForkCell<ShellState>,
) -> Result<bool, Report<CmdError>> {
    if letters.contains(&b'p') {
        let names: Vec<ShortCStr> = operands
            .iter()
            .map(|operand| operand.name().clone())
            .collect();
        return list::list(surface, letters, &names, cell);
    }
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    let mut rejected = false;
    for operand in operands {
        rejected |= match operand {
            Operand::Word(name, value) => {
                apply::operand(surface, letters, name, value.clone(), &mut state)
            }
            Operand::Array { name, elements } => {
                apply::array(surface, letters, name, elements, &mut state)
            }
        };
    }
    Ok(rejected)
}

/// The no-operand form: every name the letters keep, in the surface's rendering.
fn listing(
    surface: &specs::Surface,
    letters: &[u8],
    cell: &ForkCell<ShellState>,
) -> Result<bool, Report<CmdError>> {
    let state = cell.borrow().change_context(CmdError::Never)?;
    let names = list::every_name(&state, &list::Mode::of(surface, letters));
    drop(state);
    list::list(surface, letters, &names, cell)
}

#[cfg(test)]
mod tests;
