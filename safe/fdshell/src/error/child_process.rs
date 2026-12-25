//! Child process execution errors.
//!
//! Covers failures in forked child processes and the replacer (`exec`) command.

// mutants: -C --lib -- -E 'test(/^error::child_process::/)'

use sys::ShortCStr;

/// [ChildProcessError] Child process execution errors
#[derive(displaydoc::Display, Debug)]
pub(crate) enum ChildProcessError {
    /// redirect in child failed
    RedirectFailed,
    /// argument substitution in child failed
    SubstituteFailed,
    /// state borrow in child failed
    BorrowFailed,
    /// "{0}" is not a shell builtin
    NotABuiltin(ShortCStr),
    /// failed to resolve command path: "{0}"
    ResolveFailed(ShortCStr),
    /// "{0}" not found
    NotFound(ShortCStr),
    /// strict mode forbids absolute program paths: run a bare name found by a
    /// relative `PATH`, or a path relative to the shell's working directory
    StrictPath(ShortCStr),
    /// strict mode forbids a symlinked program path: '{0}'
    StrictSymlink(ShortCStr),
    /// execveat failed
    ExecFailed,
    /// builtin execution failed
    BuiltinExecutionFailed,
    /// missing argument
    MissingArg,
    /// failed to report the last argument to the parent
    LastArgSend,
    /// failed to report an assignment to the parent
    ReportSend,
    /// fd export for execveat failed
    ExportFailed,
    /// failed to close inherited fd in pipeline child
    InheritedFdClose,
    /// compound command in a pipeline stage failed
    StageFailed,
    /// user function in a pipeline stage failed
    UserFunctionFailed,
    /// a nounset or parameter-error expansion failure already reported once in this child
    FatalExpansion,
    /// impossible error state (should never occur)
    // Truly never: `replacer.rs` folds word text that the parser keeps NUL-free, and
    // `child/error.rs`'s §4.17 arm only relabels `BuiltinError::Never`, whose sites all
    // sit in the proven classes (ShortCStr bookkeeping, same-function bounds, complete
    // dispatch predicates). Chore #516: excluded from later respawns.
    Never,
}

impl ChildProcessError {
    pub fn exit_code(&self) -> i32 {
        match self {
            Self::NotFound(_) => 127,
            Self::NotABuiltin(_)
            | Self::RedirectFailed
            | Self::SubstituteFailed
            | Self::BorrowFailed
            | Self::ResolveFailed(_)
            | Self::StrictPath(_)
            | Self::StrictSymlink(_)
            | Self::ExecFailed
            | Self::BuiltinExecutionFailed
            | Self::MissingArg
            | Self::LastArgSend
            | Self::ReportSend
            | Self::ExportFailed
            | Self::InheritedFdClose
            | Self::StageFailed
            | Self::UserFunctionFailed
            | Self::FatalExpansion
            | Self::Never => 1,
        }
    }
}

impl core::error::Error for ChildProcessError {}

#[cfg(test)]
mod tests;
