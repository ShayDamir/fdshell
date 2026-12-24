// mutants: -C --lib -C --test -C times -- -E 'test(/^intercept::times/) | binary(times)'

use alloc::format;
use error_stack::{Report, ResultExt};

use crate::error::cmd::CmdError;
use crate::state::ShellState;
use crate::time_exec::report::minutes;
use sys::fork_cell::ForkCell;

/// `times` — the shell's and the reaped children's accumulated user/sys CPU
/// times, in bash's layout: two space-separated minutes-form lines, self
/// user/sys then children user/sys, no labels.
pub(crate) fn run_times(
    line: &[u8],
    cmdline: &crate::parse::CommandLine,
    cell: &ForkCell<ShellState>,
) -> Result<bool, Report<CmdError>> {
    super::validation::validate_intercept_no_builtin(line, "times", cmdline)?;
    let self_t = sys::getrusage::self_usage().change_context(CmdError::TimesUsage)?;
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    let out = format!(
        "{} {}\n{} {}\n",
        minutes(self_t.utime),
        minutes(self_t.stime),
        minutes(state.child_utime),
        minutes(state.child_stime),
    );
    sys::OUT
        .write_all(out.as_bytes())
        .change_context(CmdError::ListingWriteFailed("times"))?;
    state.set_last_exit(0);
    Ok(true)
}

#[cfg(test)]
mod tests;
