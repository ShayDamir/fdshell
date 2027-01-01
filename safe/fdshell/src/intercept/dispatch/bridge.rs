// mutants: --include-test fdshell --include-test history --include-test timeout --include-test sendmsg --include-test local

use alloc::vec::Vec;
use error_stack::Report;

use super::super::Handled;
use crate::error::cmd::CmdError;
use crate::error::cmd::fc::FcError;
use crate::error::cmd::history::HistoryError;
use crate::error::cmd::landlock::LandlockError;
use crate::error::cmd::local::LocalError;
use crate::error::cmd::sendmsg::SendmsgError;
use crate::error::cmd::timeout::TimeoutError;

/// A `Never` stays a `Never` (STYLE §4.17); every other report rides the
/// runtime channel under `CmdError::BuiltinFailed`, like every sibling
/// builtin.
fn ride_never<E>(
    result: Result<Option<Handled>, Report<E>>,
    never: impl Fn(&E) -> bool,
) -> Result<Option<Handled>, Report<CmdError>>
where
    E: core::error::Error + Send + Sync + 'static,
{
    result.map_err(|report| {
        if never(report.current_context()) {
            report.change_context(CmdError::Never)
        } else {
            report.change_context(CmdError::BuiltinFailed)
        }
    })
}

/// Bridge an `fc` report to the statement layer.
pub(super) fn bridge_fc(
    result: Result<Option<Handled>, Report<FcError>>,
) -> Result<Option<Handled>, Report<CmdError>> {
    ride_never(result, |e| matches!(e, FcError::Never))
}

/// The `history` bridge, as [`bridge_fc`].
pub(super) fn bridge_history(
    result: Result<Option<Handled>, Report<HistoryError>>,
) -> Result<Option<Handled>, Report<CmdError>> {
    ride_never(result, |e| matches!(e, HistoryError::Never))
}

/// The `landlock` bridge, as [`bridge_timeout`], except the validator and
/// expansion frames survive: a `builtin landlock` rejection must name the
/// command, not ride under `BuiltinFailed`.
pub(super) fn bridge_landlock(
    result: Result<Option<Handled>, Report<LandlockError>>,
) -> Result<Option<Handled>, Report<CmdError>> {
    result.map_err(|report| {
        let next = match *report.current_context() {
            LandlockError::Never => CmdError::Never,
            LandlockError::Resolve => CmdError::Resolve,
            LandlockError::BuiltinKeywordNotSupported { command } => {
                CmdError::BuiltinKeywordNotSupported { command }
            }
            LandlockError::CapturesNotSupported { command } => {
                CmdError::CapturesNotSupported { command }
            }
            _ => CmdError::BuiltinFailed,
        };
        report.change_context(next)
    })
}

/// The `timeout` bridge, as [`bridge_fc`].
pub(super) fn bridge_timeout(
    result: Result<Option<Handled>, Report<TimeoutError>>,
) -> Result<Option<Handled>, Report<CmdError>> {
    ride_never(result, |e| matches!(e, TimeoutError::Never))
}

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

/// The `sendmsg` bridge, as [`bridge_fc`].
pub(super) fn bridge_sendmsg(
    result: Result<Option<Handled>, Report<SendmsgError>>,
) -> Result<Option<Handled>, Report<CmdError>> {
    ride_never(result, |e| matches!(e, SendmsgError::Never))
}

#[cfg(test)]
mod tests;
