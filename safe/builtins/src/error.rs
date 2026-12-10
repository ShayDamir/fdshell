//! Typed errors for builtin commands.
//!
//! Replaces raw `i32` errno returns so callers can match on the specific
//! problem instead of decoding integer constants.

/// Errors that can occur in builtin command dispatch and execution.
///
/// Each variant describes a single, distinct cause.
#[derive(displaydoc::Display, Debug)]
pub enum BuiltinError {
    /// user requested help text with `--help` / `-h`
    Help,
    /// missing argument {0}
    MissingArgument(&'static str),
    /// invalid argument {0}
    InvalidArgument(&'static str),
    /// invalid format string
    InvalidFormat,
    /// syscall failed
    Syscall,
    /// unknown builtin
    Unknown,
    /// I/O error
    Io,
    /// failed to send fd to parent shell
    SendFdFailed,
    /// opened file is not the same file as the --same-as reference fd
    SameAsMismatch,
    /// no fd variable with that name is set
    FdVarNotFound,
    /// strict mode requires an explicit `--dirfd` (the CWD / `AT_FDCWD` is not allowed)
    StrictRequiresDirfd,
    /// strict mode forbids absolute paths (use a path relative to `--dirfd`)
    StrictAbsolutePath,
    /// strict mode requires an explicit `--mode` (implicit permissions are not allowed)
    StrictRequiresMode,
    /// the created object's mode (after the umask) denies the builtin's own reopen — check --mode and umask
    ModeReopenDenied,
    /// test: malformed expression (expected a string, `OP ARG`, or `ARG OP ARG`)
    TestUsage,
    /// test: operand is not an integer
    TestNonInteger,
    /// test: missing closing ']'
    TestMissingCloseBracket,
    /// test: expression nested too deeply; reduce the nesting of `( )` groups and `!`
    TestNestedTooDeep,
    /// impossible error state (should never occur)
    // Truly never: the crate has zero producers of its own — the proof is a repo-wide
    // grep, and AGENTS.md's `dead_code` allowance keeps the variant. The producers in
    // the `child/` layer are §4.11 bounds (`get(..n)` read/ioctl counts, `split_eq`'s
    // own `find_byte`, hex-pair and `dump_read` chunk bounds), dispatch-completeness
    // `_` arms gated by the caller's predicate, the `Ok(())` arm of an always-`Err`
    // result, `NoNul` pushes and CStr-derived bytes. Pinned by
    // `child/test/tests.rs::unknown_ops_are_never`.
    // LESSONS: "A NUL byte is reachable only at the entry points that ingest outside bytes"
    // Chore #565: excluded from later respawns.
    Never,
}

impl core::error::Error for BuiltinError {}

/// Contextual suggestion attached to `InvalidArgument` errors.
///
/// Attached via `.attach_opaque()` so it appears in the error chain.
#[derive(Debug)]
pub struct Suggestion(pub &'static str);

/// Errors from parsing flag values (hex or named).
#[derive(displaydoc::Display, Debug)]
pub enum FlagParseError {
    /// invalid hexadecimal flag value
    HexParse,
    /// invalid UTF-8 in flag value
    Utf8,
    /// unknown flag name
    Unknown,
}

impl core::error::Error for FlagParseError {}

/// Errors from parsing mode values (octal/hex).
#[derive(displaydoc::Display, Debug)]
pub enum ModeParseError {
    /// failed to parse mode value
    ParseFailed,
    /// invalid UTF-8 in mode value
    Utf8,
}

impl core::error::Error for ModeParseError {}

/// Errors from parsing time spec values (`now`/`omit`/epoch seconds).
#[derive(displaydoc::Display, Debug)]
pub enum TimeParseError {
    /// failed to parse time spec value
    ParseFailed,
    /// invalid UTF-8 in time spec value
    Utf8,
}

impl core::error::Error for TimeParseError {}
