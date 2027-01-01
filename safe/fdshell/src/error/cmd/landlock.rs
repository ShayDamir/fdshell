//! The `landlock` command's own errors, split from `CmdError` because
//! `error/cmd/error.rs` is at the 90 LoC budget (STYLE.md §2.2); the intercept
//! dispatch boundary bridges them like `timeout`'s (task #526).

/// [LandlockError] `landlock` command errors
#[derive(displaydoc::Display, Debug)]
pub(crate) enum LandlockError {
    /// landlock: no `--allow-*` rule given (usage: landlock --allow-rw %var --restrict)
    LandlockNoRule,
    /// landlock: missing `--restrict`
    LandlockNoRestrict,
    /// landlock: '{value}' is not a valid flag or argument
    LandlockBadFlag { value: sys::ShortCStr },
    /// landlock: missing %var argument (usage: landlock --allow-rw %var --restrict)
    LandlockNoVar,
    /// landlock: fd variable not set
    LandlockFdNotFound,
    /// landlock: kernel ABI too old for `--allow-rw` (TRUNCATE needs ABI 3)
    LandlockVersion,
    /// landlock: failed to restrict the shell
    LandlockSyscall,
    /// {command}: `builtin`/`command` prefix is not supported
    BuiltinKeywordNotSupported { command: &'static str },
    /// {command}: captures are not supported
    CapturesNotSupported { command: &'static str },
    /// resolution error
    Resolve,
    /// impossible error state (should never occur)
    Never,
}

impl core::error::Error for LandlockError {}
