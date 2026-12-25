//! The `fc` builtin's own errors (task #649, split from `error/cmd.rs`); the
//! intercept dispatch boundary adds the `CmdError::BuiltinFailed` frame, so
//! the report converts like every sibling builtin's (task #809). Measured
//! against bash 5.3.20 on this host: an unparseable operand is
//! `fc: no command found`.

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
    // Truly never: the six sites sit in proven classes — the validator fallback in
    // `fc_cmd.rs` maps exactly the two variants carried above, the two ForkCell reads
    // (`fc_cmd/edit.rs`'s `borrow_mut()` after the editor's launch and
    // `fc_cmd/editor.rs`'s `borrow()` for `${FCEDIT:-$EDITOR}`) run with no borrow held
    // — the tree's rule forbids a clash — and every `as_bytes()` on a local word
    // (`fc_cmd/list.rs`, and `fc_cmd/parse.rs` twice) fails only with `BadState`.
    // LESSONS: "Never hold a ForkCell borrow across a recursive call that re-borrows"
    // Chore #579: excluded from later respawns.
    Never,
}

impl core::error::Error for FcError {}
