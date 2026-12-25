//! The `local` builtin's own errors (split from `error/cmd.rs`, task #798);
//! the intercept dispatch boundary bridges them to `CmdError`, preserving
//! the `Never`/`Resolve` frames and the capture/builtin-keyword shapes.

/// [LocalError] `local` builtin errors
#[derive(displaydoc::Display, Debug)]
pub(crate) enum LocalError {
    /// local: can only be used in a function
    OutsideFunction,
    /// local: '{name}' is not a valid variable name
    BadName { name: sys::ShortCStr },
    /// {command}: `builtin`/`command` prefix is not supported
    BuiltinKeywordNotSupported { command: &'static str },
    /// {command}: captures are not supported
    CapturesNotSupported { command: &'static str },
    /// resolution error
    Resolve,
    /// local: failed to write to standard output
    WriteFailed,
    /// local failed
    Failed,
    /// impossible error state (should never occur)
    Never,
}

impl core::error::Error for LocalError {}
