//! Launch / child execution errors (launch.rs, child/*.rs).

/// [LaunchError] Launch / child execution errors
#[derive(displaydoc::Display, Debug)]
pub(crate) enum LaunchError {
    /// fork syscall failed
    Fork,
    /// child exec syscall failed
    Exec,
    /// builtin dispatch in child failed
    BuiltinDispatch,
    /// redirect file open failed
    Redirect,
    /// capture socketpair creation failed
    CaptureSocket,
    /// state borrow failed
    Borrow,
    /// failed to receive the last argument from the child
    LastArg,
    /// last argument report from the child exceeds the size limit
    LastArgTooLarge,
    /// failed to receive an assignment report from the child
    ReportRecv,
    /// assignment report from the child exceeds the size limit
    ReportTooLarge,
    /// the stop report at the prompt failed to reach standard output
    ReportWriteFailed,
    /// impossible error state (should never occur)
    // Truly never: `last_arg.rs`'s tag check only ever sees the child's own `$_`
    // message — it is the first message on the socket, a builtin sending captures
    // runs only after the exec — and its `get(..n)` bound is a read count bounded by
    // the buffer (§4.11), reached through `fd_read.rs`'s `on_never` arm. The one
    // producer added since is the same bookkeeping class: `postlaunch/job_control.rs`'s
    // re-context of `intercept/jobs_cmd/format.rs`'s `render`, whose name and command
    // columns go through `as_bytes()` and fail only with `BadState`.
    // Chore #516, re-verified #579: excluded from later respawns.
    Never,
}

impl core::error::Error for LaunchError {}
