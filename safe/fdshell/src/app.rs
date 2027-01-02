/// Top-level error for fdshell
#[derive(Debug, displaydoc::Display)]
pub enum AppError {
    /// initialization failed
    Init,
    /// command execution failed
    Exec,
    /// CWD directory open failed
    Cwd,
    /// input read error
    Read,
    /// state borrow failed
    Borrow,
    /// usage: fdshell [-c cmd] [name args...] or fdshell [--dirfd fd|--fd fd] script [args...]
    Usage,
    /// missing value for --{0}
    MissingValue(&'static str),
    /// invalid fd number for --{0}
    InvalidFdNumber(&'static str),
    /// failed to set CLOEXEC on --fd
    CloexecFailed,
    /// failed to open the startup configuration file
    ConfigOpen,
    /// failed to read script file
    ScriptRead,
    /// script exceeds the size limit; use a smaller script
    ScriptTooLarge,
    /// input line exceeds the size limit; keep lines shorter
    LineTooLarge,
    /// missing script path after --dirfd
    MissingScriptPath,
    /// script file contains NUL bytes; strip them and run it again
    ScriptNul,
    /// terminal mode could not be restored; check that stdin is a terminal
    TerminalMode,
    /// job-status report could not be written to stderr; check that stderr is usable
    ReportWriteFailed,
    /// impossible
    // Truly never: `cli.rs`'s `as_bytes()` is ShortCStr bookkeeping (only BadState) on
    // argv words, and `repl/line/reader.rs` keeps `pos <= len` by its own invariant, so
    // `get(pos..len)` and the `get(..i)` fed by `position()` on that same slice stay in
    // range — `chunk()`'s `get(..len)` is the same read, `repl/line/reader/shared.rs`'s
    // and `repl/line/reader/read_into.rs`'s `get` read a `\n` position the same slice
    // just answered, and `repl/line/session/canonical.rs` slices a chunk it just read.
    // The producers added since are the same classes. `interrupt.rs`'s
    // `kill(getpid(), SIGINT)` admits neither EPERM nor EINVAL against self, and its
    // `run_pending` re-context is a §4.17 `Never`→`Never` relabel.
    // `job_control/notify.rs`'s `jobs.list()` is the poll/waitid errno class
    // (`state/jobs/list.rs`: EINTR retried in place, a pidfd the table holds pins the
    // task); its `render` and `repl/prompt/sized.rs`'s `as_bytes()` are bookkeeping;
    // and its removal `ok_or` is the same-borrow invariant — the row came from
    // `list()` in the borrow above it, and nothing reaps in between.
    // Chore #516, re-verified #579: excluded from later respawns.
    Never,
}

impl core::error::Error for AppError {}
