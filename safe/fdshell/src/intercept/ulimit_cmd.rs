// mutants: --include-test fdshell --include-test ulimit --include-test xtrace

//! `ulimit [-HSa] [-cdeflmnstuv] [limit]` — bash-compatible resource limits.
//!
//! Runs in-shell: limits are per-process and children inherit them, so an
//! intercept is the right home (like bash's own `ulimit` builtin).

use alloc::vec::Vec;
use error_stack::{Report, ResultExt};

use crate::error::cmd::CmdError;
use crate::state::ShellState;
use crate::substitute::PercentArm;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

mod help;
mod list;
mod parse;
mod resources;
mod set;

pub(crate) fn run_ulimit(
    line: &[u8],
    cmdline: &crate::parse::CommandLine,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<ShortCStr>, Report<CmdError>> {
    super::validation::validate_intercept_traced(line, "ulimit", cmdline, cell)?;
    // The limit value is expanded before the grammar reads it (task #632 R1).
    let fields = super::expanded_words(cmdline, PercentArm::Fires, cell)?;
    if crate::help_scan::short(&fields, b"SHabcdefiklmnpqrstuvxPRT", b"", b"") {
        crate::help_scan::print(help::HELP);
        cell.borrow_mut()
            .change_context(CmdError::Never)?
            .set_last_exit(2);
        return Ok(fields);
    }
    crate::xtrace::trace(b"ulimit", &fields, cell);
    let parsed = parse::parse(&fields)?;
    if parsed.list {
        let out = list::list(parsed.hard)?;
        sys::OUT
            .write_all(&out)
            .change_context(CmdError::ListingWriteFailed("ulimit"))?;
    } else {
        let res = parsed.resource.unwrap_or(resources::DEFAULT);
        match parsed.value {
            Some(value) => set::set_limit(res, parsed.hard, parsed.soft, value)?,
            None => {
                let lim = sys::rlimit::get(res.id).change_context(CmdError::UlimitGet)?;
                let raw = if parsed.hard { lim.hard } else { lim.soft };
                let mut out = Vec::new();
                list::value_bytes(raw, res, &mut out);
                out.push(b'\n');
                sys::OUT
                    .write_all(&out)
                    .change_context(CmdError::ListingWriteFailed("ulimit"))?;
            }
        }
    }
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    state.set_last_exit(0);
    Ok(fields)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
