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
    // range — `chunk()`'s `get(..len)` is the same read, and `repl/line/session/canonical.rs`
    // slices a chunk it just read, so the bounds are the reader's answer. Chore #516:
    // excluded from later respawns.
    Never,
}

impl core::error::Error for AppError {}
