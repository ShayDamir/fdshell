//! Applying the expanded prefix to the shell state, and restoring it.

// mutants: -C --lib -- -E 'test(/^run_env::/)'

mod save;

pub use save::{EnvSave, restore};

use crate::error::cmd::CmdError;
use crate::state::{ShellState, readonly};
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use sys::fork_cell::ForkCell;

use super::EnvAssign;

/// Parent-side (functions, intercepts): apply now, return the previous
/// values for `restore`.
pub fn apply(
    env: &[EnvAssign],
    cell: &ForkCell<ShellState>,
) -> Result<Option<EnvSave>, Report<CmdError>> {
    if env.is_empty() {
        return Ok(None);
    }
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    let mut save = EnvSave {
        entries: Vec::new(),
        old_ifs: None,
        old_optind: None,
    };
    for a in env {
        save::record(&mut save, &mut state, &a.name);
        apply_one(&mut state, a);
    }
    Ok(Some(save))
}

/// Fork-side: apply in the forked child after arg substitution; the child
/// exits, so no restore.
pub fn apply_child(env: &[EnvAssign], cell: &ForkCell<ShellState>) -> Result<(), Report<CmdError>> {
    if env.is_empty() {
        return Ok(());
    }
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    for a in env {
        // The child's own write is **silent**: bash's prefix assignment reaches
        // the child's environment and prints nothing, and the parent-side
        // [`apply`] owns the line (measured, task #732 — a readonly prefix
        // reported twice here, once per process).
        state.set_var(a.name.clone(), a.value.clone());
        state.exports.insert(a.name.clone(), Some(a.value.clone()));
    }
    Ok(())
}

/// One prefix word: the store write, the carried row, and bash's bare violation
/// line when a readonly name refuses it (task #732). The status is **not** this
/// report's — the command runs and keeps its own (measured `readonly x=1; x=2
/// true` answers rc 0).
fn apply_one(state: &mut ShellState, a: &EnvAssign) {
    if !state.set_var(a.name.clone(), a.value.clone()) {
        readonly::report(state, &a.name);
        return;
    }
    state.exports.insert(a.name.clone(), Some(a.value.clone()));
}
