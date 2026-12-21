// mutants: -C --lib -C --test -C local -- -E 'test(/^intercept::local::/) | binary(local)'
//! `local NAME[=value] …` — string variables scoped to the current function
//! call. A value is expanded with `substitute_arg` and the value word's own
//! quote mask (no IFS splitting, no globbing — the bare-assignment rule, as
//! `run_dispatch/assign_str.rs`), and a glued `NAME=(…)` region is one operand
//! whose elements go through the argument pipeline (task #800). A bare `NAME`
//! declares the variable unset for the call; `local` with no arguments lists the
//! call's locals.
//!
//! The shadowed values are restored when the function call returns
//! (`state/frames.rs`), which is why `local` is legal only inside a function.
//!
//! Each operand's name is judged by the identifier rule of `crate::ident`
//! (task #699): a rejected name prints bash's line, leaves no shadow and no
//! store behind, the call's other operands are still applied in order, and the
//! status becomes 1 while the script keeps running. The empty / `%` /
//! leading-`-` names keep the house report of `expand.rs::bad_name`, and the
//! `+=` append form is task #776's.

mod expand;
mod list;

use alloc::vec::Vec;
use error_stack::{Report, ResultExt, ensure};
use sys::fork_cell::ForkCell;
use sys::{ImportedStr, ScriptText, ShortCStr};

use crate::array_operand::{Operand, consumed_word};
use crate::error::cmd::CmdError;
use crate::ident;
use crate::parse::CommandLine;
use crate::state::{ShellState, readonly};

pub(crate) fn run_local(
    line: &[u8],
    cmdline: &CommandLine,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Option<Vec<ShortCStr>>, Report<CmdError>> {
    super::validation::validate_intercept_no_builtin(line, "local", cmdline)?;
    {
        // A shared borrow, scoped so it is dropped before any later borrow.
        let state = cell.borrow().change_context(CmdError::Never)?;
        ensure!(state.in_frame(), CmdError::LocalOutsideFunction);
    }
    if cmdline.args.is_empty() {
        list::list_locals(cell)?;
        return Ok(Some(Vec::new()));
    }
    let operands = expand::operands(cmdline, text, cell)?;
    let consumed: Vec<ShortCStr> = operands.iter().map(consumed_word).collect();
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    let mut rejected = false;
    for operand in &operands {
        rejected |= apply(&mut state, operand)?;
    }
    state.set_last_exit(if rejected { 1 } else { 0 });
    Ok(Some(consumed))
}

/// One operand, applied in order. The readonly check runs **before** `shadow` and
/// before the name rule: a refused `local` takes no shadow, so the outer value
/// stays visible inside the call (measured `local: x: readonly variable`, `[1]`).
/// A rejected name leaves nothing behind, and bash prints one line per rejected
/// operand while the call keeps going.
fn apply(state: &mut ShellState, operand: &Operand) -> Result<bool, Report<CmdError>> {
    let name = operand.name();
    if state.is_readonly(name) {
        readonly::report_labelled(state, c"local", name);
        return Ok(true);
    }
    if !ident::is_valid_identifier(name.as_bytes().unwrap_or(&[])) {
        ident::print(&ident::diagnostic(
            &state.program_name.value,
            c"local",
            &consumed_word(operand),
        ));
        return Ok(true);
    }
    state.shadow(name)?;
    // Both shapes take the **array store** entry away as well (task #532): bash's
    // `local a` over `a=(1 2)` answers `[]` inside and `1 2` outside, and
    // `local a=zz` answers `zz` inside — the store is shadowed with the word's
    // own shape, and `state/frames.rs` puts it back at the call's return.
    state.remove_str_array(name);
    match operand {
        Operand::Array { elements, .. } => {
            state.set_str_array(name, elements.clone());
        }
        Operand::Word(_, value) => store(state, name, value.clone()),
    }
    Ok(false)
}

/// Store one shadowed word: `Some` assigns and exports it (so children forked
/// inside the call see it, as bash), `None` — the declare form `local NAME` —
/// leaves the name unset. The export attribute stays global in bash, so the
/// declare form leaves `exports` untouched.
fn store(state: &mut ShellState, name: &ShortCStr, value: Option<ImportedStr>) {
    match value {
        Some(v) => {
            state.set_var(name.clone(), v.clone());
            let _ = state.exports.insert(name.clone(), Some(v));
        }
        None => {
            let _ = state.strings.remove(name);
        }
    }
}

#[cfg(test)]
mod tests;
