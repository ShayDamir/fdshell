// mutants: -C --lib -- -E 'test(/^repl::line::reader::policy::/)'

//! The errno policy of the prompt reader's own `read` (task #18): which answers mean "the
//! terminal is not mine yet, ask again", and which stay the caller's report. The decision is data
//! so it is pinned in-process; `reader.rs` keeps the syscall thin.

use sys::SyscallError;
use sys::errno::{EINTR, EIO};

/// The two errnos a policed terminal answers a shell that has handed the terminal to a job's
/// group: `EIO` is the kernel's answer to a background group's read when the polling signal is
/// blocked or ignored, `EINTR` when a handler has flagged it (the architecture's rule: handlers
/// flag, they do not act — LESSONS: "The deferred trap executor is the only runner; handlers flag,
/// tables store"). Neither is something the user can fix, and the terminal does come back, so the
/// read is simply asked again. Every other errno is the caller's own report (task #585's per-site
/// rule), so the retry is not a blanket "any error, ask again": a closed or full input would spin
/// forever. The pty rows of `tests/job_control.rs` are where a hand-over actually happens.
pub(crate) fn not_mine_yet(err: SyscallError) -> bool {
    matches!(err.errno(), EINTR | EIO)
}

#[cfg(test)]
mod tests;
