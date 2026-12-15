//! The `fc` builtin's own errors (task #649, split from `error/cmd.rs`); the
//! intercept dispatch boundary adds the statement layer's `CmdError::Parse`
//! frame, as the `timeout`/`sendmsg` precedent does. Measured against bash
//! 5.3.20 on this host: an unparseable operand is `fc: no command found`.

/// [FcError] `fc` builtin errors
#[derive(displaydoc::Display, Debug)]
pub(crate) enum FcError {
    /// fc: '-{flag}': invalid option
    /// fc: usage: fc [-e ename] [-lnr] [first] [last] or fc -s [pat=rep] [command]
    InvalidOption { flag: char },
    /// fc: '-e': option requires an argument
    /// fc: usage: fc [-e ename] [-lnr] [first] [last] or fc -s [pat=rep] [command]
    OptionNeedsArg,
    /// fc: no command found
    NoCommand,
    /// fc: failed to create the edit file
    TempCreate,
    /// fc: failed to write the edit file
    TempWrite,
    /// fc: failed to read the edited lines
    TempRead,
    /// fc: failed to remove the edit file
    TempUnlink,
    /// fc: failed to write to standard output
    WriteOut,
    /// fc: failed to launch the editor
    Launch,
    /// fc: failed to wait for the editor
    Wait,
    /// {command}: `builtin`/`command` prefix is not supported
    BuiltinKeywordNotSupported { command: &'static str },
    /// {command}: captures are not supported
    CapturesNotSupported { command: &'static str },
    /// resolution error
    Resolve,
    /// impossible error state (should never occur)
    // Truly never: the sites sit in proven classes — the validator fallback maps
    // exactly the two variants carried above, `fc_cmd.rs`'s `borrow_mut()` clash
    // needs a borrow held across a nested borrow of the same cell, and every
    // `as_bytes()` on a local word fails only with `ShortCStrError::BadState`.
    // LESSONS: "Never hold a ForkCell borrow across a recursive call that re-borrows"
    Never,
}

impl core::error::Error for FcError {}
