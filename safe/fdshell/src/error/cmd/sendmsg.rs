//! The `sendmsg` builtin's own errors (task #662, split from `error/cmd.rs`);
//! the intercept dispatch boundary adds the statement layer's `CmdError::Parse`
//! frame, as the parse layer's reports do (LESSONS: "An unclosed block is a
//! statement-layer report, so it must name the construct").

/// [SendmsgError] `sendmsg` builtin errors
#[derive(displaydoc::Display, Debug)]
pub(crate) enum SendmsgError {
    /// sendmsg: socket must be an fd variable or a valid fd number
    SendmsgBadSocket,
    /// sendmsg: unknown argument (usage: sendmsg %sock [--msg TEXT | --msgfd %var COUNT] [--fd %var]... [--passcred])
    SendmsgUsage,
    /// sendmsg: use --msg or --msgfd, not both
    SendmsgPayloadConflict,
    /// sendmsg: --msgfd payload contains NUL bytes
    SendmsgBadPayload,
    /// sendmsg: an empty payload cannot carry --fd vars (stream sockets drop them)
    SendmsgEmptyPayload,
    /// sendmsg: at most 64 --fd vars per message
    SendmsgTooManyFds,
    /// sendmsg: failed to dup an fd variable
    SendmsgFds,
    /// sendmsg: failed to enable SO_PASSCRED
    SendmsgCred,
    /// sendmsg: failed to send the message
    SendmsgSyscall,
    /// fd variable not set
    FdNotSet,
    /// resolution error
    SendmsgResolve,
    /// {command}: `builtin`/`command` prefix is not supported
    BuiltinKeywordNotSupported { command: &'static str },
    /// {command}: captures are not supported
    CapturesNotSupported { command: &'static str },
    /// impossible error state (should never occur)
    // Truly never: the three `as_bytes()` sites fail only with `ShortCStrError::BadState`
    // (the type's own bookkeeping invariant), the `borrow_mut()` clash needs a borrow held
    // across a nested borrow of the same cell, which the tree's rule forbids, and the shared
    // validator produces exactly the two variants carried above.
    // LESSONS: "Never hold a ForkCell borrow across a recursive call that re-borrows"
    Never,
}

impl core::error::Error for SendmsgError {}
