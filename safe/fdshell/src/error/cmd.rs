//! Command dispatch errors (run.rs, cond.rs).

pub(crate) mod timeout;

/// [CmdError] Command dispatch errors
#[derive(displaydoc::Display, Debug)]
pub enum CmdError {
    /// invalid command
    Invalid,
    /// exit: invalid argument
    ExitArgInvalid,
    /// {command}: captures are not supported
    CapturesNotSupported { command: &'static str },
    /// {command}: `builtin`/`command` prefix is not supported
    BuiltinKeywordNotSupported { command: &'static str },
    /// parse error
    Parse,
    /// launch failed
    Launch,
    /// pipeline failed
    Pipeline,
    /// redirection failed
    Redirect,
    /// resolution error
    Resolve,
    /// cd failed
    Cd,
    /// cd: too many arguments
    CdTooManyArgs,
    /// cd: failed to write the new directory to standard output
    CdDashWrite,
    /// invalid export name
    ExportName,
    /// fd pass-through failed
    FdPass,
    /// task management failed
    Task,
    /// a `wait` round failed
    Wait,
    /// times: failed to read resource usage
    TimesUsage,
    /// time: failed to read the clock
    TimeClock,
    /// time: failed to read resource usage
    TimeUsage,
    /// envfilter: missing arguments (try --help)
    EnvfilterNoArgs,
    /// envfilter: unknown flag
    EnvfilterUnknownFlag,
    /// {0} requires a pattern
    PatternRequired(&'static str),
    /// read failed
    Read,
    /// source: missing file argument (usage: source <file> [args...])
    SourceNoFile,
    /// source: failed to open file
    SourceOpen,
    /// source: failed to read file
    SourceRead,
    /// source: file contains NUL bytes
    SourceNul,
    /// source: file exceeds the size limit; use a smaller file
    SourceTooLarge,
    /// 'break' is not inside a loop
    BreakOutsideLoop,
    /// 'continue' is not inside a loop
    ContinueOutsideLoop,
    /// 'return' is not inside a function
    ReturnOutsideFunction,
    /// nesting too deep; reduce the depth of nested blocks or command substitutions
    NestingTooDeep,
    /// impossible error state (should never occur)
    // Truly never: every producer sits in a proven class — a ForkCell borrow (a clash
    // needs a borrow held across a nested borrow of the same cell), ShortCStr
    // bookkeeping like `as_bytes()` (only `BadState`), a §4.11 bounds guard on read
    // counts and parser-computed offsets, or a dispatch-completeness arm. The
    // alias-drift `get()` pair in `alias_expand/expand_at.rs` stays in range because
    // its drift counter is signed.
    // LESSONS: "Never hold a ForkCell borrow across a recursive call that re-borrows"
    // LESSONS: "A text-replacement drift counter must be signed when replacements can shrink"
    // Chore #565: excluded from later respawns.
    Never,
    /// invalid {arg}
    InvalidArgument { arg: &'static str },
    /// {0}: unknown option '{1}'
    ShellOptionUnknown(&'static str, sys::ShortCStr),
    /// alias: '{name}': not found
    AliasNotFound { name: sys::ShortCStr },
    /// fd variable not set
    FdNotSet,
    /// fd operation failed
    Fd,
    /// {name} is not an array
    NotAnArray { name: sys::ShortCStr },
    /// {name}[{index}]: index out of range
    ArrayIndexOutOfRange { name: sys::ShortCStr, index: usize },
    /// {0} {1}: '{2}' is not a byte count
    CaptureLimitBad(&'static str, &'static str, sys::ShortCStr),
    /// hash: bad usage (hash [-rd] [name [path]])
    HashUsage,
    /// hash: failed to write to standard output
    HashWriteFailed,
    /// jobs: failed to write to standard output
    JobsWriteFailed,
    /// {0}: '{1}': no such job
    NoSuchJob(&'static str, sys::ShortCStr),
    /// {0}: '{1}': ambiguous job specification
    AmbiguousJobSpec(&'static str, sys::ShortCStr),
    /// {0}: no job control
    // `fg`/`bg` are the shell's own commands and bash runs them only when it has job
    // control — a non-interactive shell answers this at rc 1 (measured), which is
    // where fdshell answers it too (README records the interactive-only gate).
    NoJobControl(&'static str),
    /// the job-control report failed to reach standard output
    // `fg`/`bg` report what they did to a job, and a report that cannot be written is
    // the user's (the `hash`/`jobs` precedent: the run aborts at rc 1).
    JobControlWriteFailed,
    /// let: expression expected
    LetExpressionExpected,
    /// local: can only be used in a function
    LocalOutsideFunction,
    /// local: '{name}' is not a valid variable name
    LocalBadName { name: sys::ShortCStr },
    /// ulimit: invalid option -{flag}
    UlimitInvalidOption { flag: char },
    /// ulimit: '{value}' is not a limit value
    UlimitBadValue { value: sys::ShortCStr },
    /// ulimit: at most one resource option
    UlimitUsage,
    /// ulimit: failed to read the limit
    UlimitGet,
    /// ulimit: failed to set the limit
    UlimitSet,
    /// signalfd: '{value}' is not a signal (name or number)
    SignalfdBadSignal { value: sys::ShortCStr },
    /// signalfd: missing %var argument (usage: signalfd %var <sig1> [sig2 ...])
    SignalfdNoVar,
    /// signalfd: '{value}' is not a valid flag
    SignalfdBadFlag { value: sys::ShortCStr },
    /// signalfd: failed to create the signalfd
    SignalfdSyscall,
    /// trap: usage: trap [action [condition ...]]
    TrapUsage,
    /// trap: '{value}': invalid signal specification
    TrapBadCondition { value: sys::ShortCStr },
    /// trap: '{value}': cannot be trapped or reset
    TrapReservedSignal { value: sys::ShortCStr },
    /// trap: failed to set the signal disposition
    TrapSigaction,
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
    /// recvmsg: usage: recvmsg [--cred VAR] %sock VAR [%fdvar ...]
    RecvmsgBadUsage,
    /// recvmsg: failed to dup the socket fd
    RecvmsgSocketSyscall,
    /// recvmsg: failed to enable SO_PASSCRED
    RecvmsgCred,
    /// recvmsg: failed to receive a message
    RecvmsgSyscall,
    /// recvmsg: the peer sent more fds than declared
    RecvmsgTooManyFds,
    /// recvmsg: the peer sent fewer fds than declared
    RecvmsgFdCountMismatch,
    /// recvmsg: payload contains NUL bytes
    RecvmsgPayloadNul,
    /// ambiguous redirect: {name}
    AmbiguousRedirect { name: sys::ShortCStr },
    /// cd: {option}: invalid option
    CdInvalidOption { option: sys::ShortCStr },
    /// {0}: event not found
    EventNotFound(sys::ShortCStr),
    /// :s{0}: substitution failed
    SubstitutionFailed(sys::ShortCStr),
}

impl core::error::Error for CmdError {}
