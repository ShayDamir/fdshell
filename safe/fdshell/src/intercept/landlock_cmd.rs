// mutants: --include-test fdshell --include-test landlock

//! `landlock --allow-* %var ... --restrict` — restrict the shell itself to
//! filesystem access beneath already-open `%fd` variables.
//!
//! Runs in-shell: `restrict_self` is process-wide and irreversible, so a
//! forked child would restrict only itself and exit — a no-op that looks
//! like a sandbox. The `signalfd` intercept is the precedent.

use alloc::vec::Vec;
use error_stack::{Report, ResultExt};

use crate::error::cmd::CmdError;
use crate::error::cmd::landlock::LandlockError;
use crate::state::ShellState;
use crate::substitute::PercentArm;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

mod parse;

pub(crate) fn run_landlock(
    line: &[u8],
    cmdline: &crate::parse::CommandLine,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<ShortCStr>, Report<LandlockError>> {
    super::validation::validate_intercept_traced(line, "landlock", cmdline, cell).map_err(
        |report| match *report.current_context() {
            CmdError::BuiltinKeywordNotSupported { command } => {
                report.change_context(LandlockError::BuiltinKeywordNotSupported { command })
            }
            CmdError::CapturesNotSupported { command } => {
                report.change_context(LandlockError::CapturesNotSupported { command })
            }
            _ => report.change_context(LandlockError::Never),
        },
    )?;
    let fields = super::expanded_words(cmdline, PercentArm::Off, cell)
        .map_err(|report| report.change_context(LandlockError::Resolve))?;
    crate::xtrace::trace(b"landlock", &fields, cell);
    let parsed = parse::parse(&fields)?;
    let resolved = resolve_fds(&parsed, cell)?;
    let rights: Vec<u64> = parsed.rules.iter().map(|(_, r)| *r).collect();
    let abi = sys::landlock::probe_version().change_context(LandlockError::LandlockSyscall)?;
    parse::check_version(abi, &rights)?;
    let ruleset = sys::landlock::create_ruleset(parse::handled_access(abi))
        .change_context(LandlockError::LandlockSyscall)?;
    for (fd, granted) in &resolved {
        sys::landlock::add_rule(&ruleset, *fd, *granted)
            .change_context(LandlockError::LandlockSyscall)?;
    }
    sys::landlock::restrict_self(&ruleset).change_context(LandlockError::LandlockSyscall)?;
    cell.borrow_mut()
        .change_context(LandlockError::Never)?
        .set_last_exit(0);
    Ok(fields)
}

/// Resolve `%var` words to raw fd numbers, dropping the cell borrow before
/// any syscall (LESSONS: "Never hold a ForkCell borrow across a recursive
/// call that re-borrows").
fn resolve_fds(
    parsed: &parse::Parsed,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<(i32, u64)>, Report<LandlockError>> {
    let state = cell.borrow().change_context(LandlockError::Never)?;
    let mut resolved = Vec::new();
    for (name, rights) in &parsed.rules {
        let var_name = name
            .strip_prefix(b"%")
            .ok_or(LandlockError::LandlockNoVar)?;
        let var = state
            .fd_var(&var_name)
            .ok_or(LandlockError::LandlockFdNotFound)?;
        resolved.push((var.fd.as_raw(), *rights));
    }
    Ok(resolved)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
