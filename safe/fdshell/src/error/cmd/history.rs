//! The `history` builtin's own errors (task #649, split from `error/cmd.rs`);
//! the intercept dispatch boundary adds the `CmdError::BuiltinFailed` frame,
//! so the report converts like every sibling builtin's (task #809). Every
//! message is measured against bash 5.3.20 on this host.

/// [HistoryError] `history` builtin errors
#[derive(displaydoc::Display, Debug)]
pub(crate) enum HistoryError {
    /// history: '{flag}': invalid option
    /// history: usage: history [-c] [-d offset] [n] or history -anrw [filename] or history -ps arg [arg...]
    InvalidOption { flag: sys::ShortCStr },
    /// history: '{flag}': option requires an argument
    /// history: usage: history [-c] [-d offset] [n] or history -anrw [filename] or history -ps arg [arg...]
    OptionNeedsArg { flag: sys::ShortCStr },
    /// history: cannot use more than one of -anrw
    AnrwExclusive,
    /// history: '{pos}': history position out of range
    OutOfRange { pos: sys::ShortCStr },
    /// history: '{value}': numeric argument required
    NotANumber { value: sys::ShortCStr },
    /// history: '{value}': invalid number
    BadOffset { value: sys::ShortCStr },
    /// history: too many arguments
    TooMany,
    /// history: HISTFILE: parameter null or not set
    NullHistfile,
    /// history: failed to write '{path}'
    Write { path: sys::ShortCStr },
    /// history: failed to read '{path}'
    Read { path: sys::ShortCStr },
    /// history: failed to write to standard output
    WriteOut,
    /// resolution error
    Resolve,
    /// {command}: `builtin`/`command` prefix is not supported
    BuiltinKeywordNotSupported { command: &'static str },
    /// {command}: captures are not supported
    CapturesNotSupported { command: &'static str },
    /// impossible error state (should never occur)
    // Truly never: the six sites sit in three proven classes — `history_cmd.rs`'s
    // validator fallback maps exactly the two variants carried above, its
    // `borrow_mut()` after `apply` runs with no borrow held (the tree's rule forbids a
    // clash), and the four `as_bytes()` on a local word
    // (`history_cmd/spec.rs` twice, `history_cmd/display.rs`, `history_cmd/parse.rs`)
    // fail only with `BadState`, the type's own invariant.
    // LESSONS: "Never hold a ForkCell borrow across a recursive call that re-borrows"
    // Chore #579: excluded from later respawns.
    Never,
}

impl core::error::Error for HistoryError {}
