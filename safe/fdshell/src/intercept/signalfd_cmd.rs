// mutants: --include-test fdshell --include-test alias --include-test cd_expand --include-test colon --include-test group --include-test hash --include-test help --include-test heredoc --include-test last_arg --include-test loops --include-test pipeline --include-test positional --include-test read --include-test recvmsg --include-test redirect_scope --include-test sendmsg --include-test set_cmd --include-test set_opts --include-test shopt --include-test signalfd --include-test source --include-test strict --include-test test --include-test timeout --include-test times --include-test trap --include-test ulimit --include-test unset --include-test wait --include-test wordsplit --include-test xtrace

//! `signalfd %var <sig1> [sig2 ...] [--flags F]` — trap signals as an fd source.
//!
//! Runs in-shell: the signalfd must be created in the shell process (the
//! signals are blocked here and delivered via the fd), so an intercept is the
//! right home — a forked child would block the signals in itself and exit.

use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use sys::ShortCStr;

use crate::error::cmd::CmdError;
use crate::state::ShellState;
use crate::substitute::PercentArm;
use sys::fork_cell::ForkCell;

mod parse;
pub(crate) mod signals;

pub(crate) fn run_signalfd(
    line: &[u8],
    cmdline: &crate::parse::CommandLine,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<ShortCStr>, Report<CmdError>> {
    super::validation::validate_intercept_traced(line, "signalfd", cmdline, cell)?;
    // The words expand before the grammar reads them (task #632 R1); the `%`
    // arm is off — `%var` is an fd-variable word (R2).
    let fields = super::expanded_words(cmdline, PercentArm::Off, cell)?;
    crate::xtrace::trace(b"signalfd", &fields, cell);
    let parsed = parse::parse(&fields)?;
    let name = parsed
        .var
        .strip_prefix(b"%")
        .ok_or(CmdError::SignalfdNoVar)?;
    let fd = sys::signalfd::signalfd(&parsed.signals, parsed.flags)
        .change_context(CmdError::SignalfdSyscall)?;
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    state.set_fd_var(
        name,
        crate::state::FdVar {
            fd,
            trace: sys::Trace::boundary(sys::Origin::Shell),
        },
    )?;
    state.set_last_exit(0);
    Ok(fields)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
