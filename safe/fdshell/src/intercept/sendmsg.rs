// mutants: -C --lib -C --test -C sendmsg -C --test -C xtrace -- -E 'test(/^intercept::sendmsg/) | binary(sendmsg) | binary(xtrace)'
//! `sendmsg %sock [--msg TEXT | --msgfd %var COUNT] [--fd %var]... [--passcred]`
//!
//! Runs in-shell: the fds sent are this process' own fd vars and the message
//! goes straight out of it — an intercept, like `read`.

use error_stack::{Report, ResultExt};

use crate::error::cmd::CmdError;
use crate::error::cmd::sendmsg::SendmsgError;
use crate::state::ShellState;
use crate::substitute::PercentArm;
use alloc::vec::Vec;
use sys::fork_cell::ForkCell;
use sys::{ImportedFd, LocalFd, ShortCStr, SyscallError};

mod fds;
mod parse;
mod payload;

pub(crate) fn run_sendmsg(
    line: &[u8],
    cmdline: &crate::parse::CommandLine,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<ShortCStr>, Report<SendmsgError>> {
    // The shared validator answers with `CmdError`; `sendmsg`'s type carries the
    // same two messages, so the conversion is per-variant (STYLE §4.5). A variant
    // the shared validator does not produce today is an invariant violation here,
    // so the fallback maps to `Never` (§4.10) rather than borrowing another's word.
    super::validation::validate_intercept_traced(line, "sendmsg", cmdline, cell).map_err(
        |report| match *report.current_context() {
            CmdError::BuiltinKeywordNotSupported { command } => {
                report.change_context(SendmsgError::BuiltinKeywordNotSupported { command })
            }
            CmdError::CapturesNotSupported { command } => {
                report.change_context(SendmsgError::CapturesNotSupported { command })
            }
            _ => report.change_context(SendmsgError::Never),
        },
    )?;
    // The words expand before the grammar reads them (task #632 R1); the `%`
    // arm is off — `%sock` and the `%var` slots are fd-variable words (R2).
    // The shared pipeline answers with `CmdError` and this type carries the same
    // report's word, so the conversion is one variant (STYLE §4.5).
    let fields = super::expanded_words(cmdline, PercentArm::Off, cell)
        .map_err(|report| report.change_context(SendmsgError::SendmsgResolve))?;
    crate::xtrace::trace(b"sendmsg", &fields, cell);
    let parsed = parse::parse(&fields)?;

    let sock = resolve_socket(&parsed.sock, cell)?;
    if parsed.passcred {
        // Opt in before sending: the kernel captures the sender's credentials
        // at send time, so a receiver's `--cred` then sees the real identity.
        sock.set_passcred()
            .change_context(SendmsgError::SendmsgCred)?;
    }
    let payload = payload::build(&parsed, cell)?;
    let fds = fds::collect_fds(&parsed.fd_vars, cell)?;
    sock.sendmsg(&payload, &fds).map_err(map_send_error)?;

    let mut state = cell.borrow_mut().change_context(SendmsgError::Never)?;
    state.set_last_exit(0);
    Ok(fields)
}

/// `%var` → dup of the var's fd (the var keeps its own); a raw number → dup
/// with CLOEXEC above the standard fds (the original is left untouched, so
/// raw sockets stay reusable by later commands).
fn resolve_socket(
    sock: &ShortCStr,
    cell: &ForkCell<ShellState>,
) -> Result<LocalFd, Report<SendmsgError>> {
    if let Some(name) = sock.strip_prefix(b"%") {
        let state = cell.borrow().change_context(SendmsgError::SendmsgFds)?;
        return state
            .fds
            .get(&name)
            .ok_or(SendmsgError::FdNotSet)
            .change_context(SendmsgError::SendmsgFds)?
            .fd
            .try_clone()
            .change_context(SendmsgError::SendmsgFds);
    }
    let fd = ImportedFd::try_from(sock).change_context(SendmsgError::SendmsgBadSocket)?;
    fd.try_dup_above(0).change_context(SendmsgError::SendmsgFds)
}

/// Map a `LocalFd::sendmsg` failure to a `SendmsgError`, keeping the chain.
fn map_send_error(e: Report<SyscallError>) -> Report<SendmsgError> {
    let cmd = match e.current_context() {
        SyscallError::EINVAL("sendmsg") => SendmsgError::SendmsgEmptyPayload,
        SyscallError::E2BIG("sendmsg") => SendmsgError::SendmsgTooManyFds,
        _ => SendmsgError::SendmsgSyscall,
    };
    Report::new(cmd).attach(e)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
