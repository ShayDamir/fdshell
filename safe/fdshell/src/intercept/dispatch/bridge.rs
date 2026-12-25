// mutants: -C --lib -C --test -C history -C --test -C timeout -C --test -C sendmsg -C --test -C local -- -E 'test(/^intercept::dispatch::/) | binary(history) | binary(timeout) | binary(sendmsg) | binary(local)'

use alloc::vec::Vec;
use error_stack::Report;

use super::super::Handled;
use crate::error::cmd::CmdError;
use crate::error::cmd::fc::FcError;
use crate::error::cmd::history::HistoryError;
use crate::error::cmd::local::LocalError;
use crate::error::cmd::sendmsg::SendmsgError;
use crate::error::cmd::timeout::TimeoutError;

/// Bridge an `fc` report to the statement layer: a `Never` stays a `Never`
/// (STYLE §4.17), every other report rides the runtime channel under
/// `CmdError::BuiltinFailed`, so it converts like every sibling builtin
/// instead of aborting as a `Parse` frame did.
pub(super) fn bridge_fc(
    result: Result<Option<Handled>, Report<FcError>>,
) -> Result<Option<Handled>, Report<CmdError>> {
    result.map_err(|report| {
        if matches!(*report.current_context(), FcError::Never) {
            report.change_context(CmdError::Never)
        } else {
            report.change_context(CmdError::BuiltinFailed)
        }
    })
}

/// The `history` bridge, as [`bridge_fc`].
pub(super) fn bridge_history(
    result: Result<Option<Handled>, Report<HistoryError>>,
) -> Result<Option<Handled>, Report<CmdError>> {
    result.map_err(|report| {
        if matches!(*report.current_context(), HistoryError::Never) {
            report.change_context(CmdError::Never)
        } else {
            report.change_context(CmdError::BuiltinFailed)
        }
    })
}

/// The `timeout` bridge, as [`bridge_fc`].
pub(super) fn bridge_timeout(
    result: Result<Option<Handled>, Report<TimeoutError>>,
) -> Result<Option<Handled>, Report<CmdError>> {
    result.map_err(|report| {
        if matches!(*report.current_context(), TimeoutError::Never) {
            report.change_context(CmdError::Never)
        } else {
            report.change_context(CmdError::BuiltinFailed)
        }
    })
}

/// The `sendmsg` bridge, as [`bridge_fc`].
/// Bridge a `local` report: preserve the `Never`/`Resolve`/capture and
/// builtin-keyword frames, name the write failure back, and ride the rest
/// under `BuiltinFailed` like every sibling builtin.
pub(super) fn bridge_local(
    result: Result<Option<Vec<sys::ShortCStr>>, Report<LocalError>>,
) -> Result<Option<Vec<sys::ShortCStr>>, Report<CmdError>> {
    result.map_err(|report| {
        let next = match report.current_context() {
            LocalError::Never => CmdError::Never,
            LocalError::Resolve => CmdError::Resolve,
            LocalError::BuiltinKeywordNotSupported { command } => {
                CmdError::BuiltinKeywordNotSupported { command }
            }
            LocalError::CapturesNotSupported { command } => {
                CmdError::CapturesNotSupported { command }
            }
            LocalError::WriteFailed => CmdError::ListingWriteFailed("local"),
            _ => CmdError::BuiltinFailed,
        };
        report.change_context(next)
    })
}

pub(super) fn bridge_sendmsg(
    result: Result<Option<Handled>, Report<SendmsgError>>,
) -> Result<Option<Handled>, Report<CmdError>> {
    result.map_err(|report| {
        if matches!(*report.current_context(), SendmsgError::Never) {
            report.change_context(CmdError::Never)
        } else {
            report.change_context(CmdError::BuiltinFailed)
        }
    })
}

#[cfg(test)]
mod tests;
