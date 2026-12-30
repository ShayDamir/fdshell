// mutants: --test-lib

//! The errno policy of the prompt reader's own `read` (task #18): which answers mean "the
//! terminal is not mine yet, ask again", and which stay the caller's report. The decision is data
//! so it is pinned in-process; `reader.rs` keeps the syscall thin.

use sys::SyscallError;
use sys::errno::{EINTR, EIO};
use sys::setpgid::ProcessGroup;

/// The errno a policed terminal answers a shell that has handed the terminal to a job's group,
/// when a handler has flagged the read: `EINTR`. Handlers flag, they do not act — LESSONS:
/// "The deferred trap executor is the only runner; handlers flag, tables store" — so the
/// terminal does come back and the read is simply asked again. Every other errno stays the
/// caller's report (task #585's per-site rule), so the retry is not a blanket "any error, ask
/// again": a closed or full input would spin forever. The `EIO` half of the old pair is split
/// off below: `EIO` is only a turn-taking answer while another group holds the terminal.
pub(crate) fn not_mine_yet(err: SyscallError) -> bool {
    err.errno() == EINTR
}

/// Whether an `EIO` read is a turn-taking answer: retry only while another process group holds
/// the terminal. When the pty's master is gone the kernel answers `EIO` forever and the shell
/// would spin in the kernel (`stime >> utime`, task #862); that case reads back as our own
/// group — or as no probe answer at all, on a non-terminal stdin or a closed fd — and the error
/// propagates as the caller's `AppError::Read` instead. The pure half, [`held_by_other`],
/// is pinned in-process.
pub(crate) fn eio_not_mine_yet(err: SyscallError, tty: &sys::ImportedFd) -> bool {
    err.errno() == EIO
        && held_by_other(
            ProcessGroup::of_self().ok(),
            sys::tcsetpgrp::tcgetpgrp(tty).ok(),
        )
}

/// The `EIO` retry predicate on the two probe answers alone: retry only when both probes
/// answered and the foreground group is not ours. A failed probe (either side) never retries —
/// a closed master is exactly the case that must not spin.
pub(crate) fn held_by_other(own: Option<ProcessGroup>, foreground: Option<ProcessGroup>) -> bool {
    matches!((own, foreground), (Some(own), Some(foreground)) if foreground != own)
}

#[cfg(test)]
mod tests;
