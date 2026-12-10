// mutants: -C --lib -- -E 'test(/child::error::/)'

use crate::error::child_process::ChildProcessError;
use builtins::error::BuiltinError;
use core::fmt::Write;
use error_stack::{Report, bail};
use sys::ShortCStr;

pub(crate) fn handle_builtin_error(
    name: ShortCStr,
    report: Report<BuiltinError>,
) -> Result<i32, Report<ChildProcessError>> {
    match *report.current_context() {
        BuiltinError::Unknown => bail!(ChildProcessError::NotABuiltin(name)),
        BuiltinError::Help => Ok(0),
        BuiltinError::InvalidArgument(_)
        | BuiltinError::MissingArgument(_)
        | BuiltinError::InvalidFormat
        | BuiltinError::FdVarNotFound
        | BuiltinError::SameAsMismatch
        | BuiltinError::StrictRequiresDirfd
        | BuiltinError::StrictAbsolutePath
        | BuiltinError::StrictRequiresMode
        | BuiltinError::ModeReopenDenied => {
            let _ = writeln!(crate::io::Stderr, "{report:?}");
            Ok(1)
        }
        BuiltinError::TestUsage
        | BuiltinError::TestNonInteger
        | BuiltinError::TestMissingCloseBracket
        | BuiltinError::TestNestedTooDeep => {
            let _ = writeln!(crate::io::Stderr, "{report:?}");
            Ok(2)
        }
        BuiltinError::Io => Err(report.change_context(ChildProcessError::BuiltinExecutionFailed)),
        BuiltinError::Syscall => {
            if let Some(e) = report.downcast_ref::<sys::SyscallError>() {
                Ok(e.errno())
            } else {
                Ok(1)
            }
        }
        BuiltinError::SendFdFailed => {
            let _ = writeln!(crate::io::Stderr, "{report:?}");
            Ok(1)
        }
        BuiltinError::Never => Err(report.change_context(ChildProcessError::Never)),
    }
}

#[cfg(test)]
mod tests;
