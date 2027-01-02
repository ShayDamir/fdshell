//! The `CmdError` enum itself (split from `cmd.rs`, task #850: the enum alone
//! would pass 90 LoC once `JobTerminated` landed).

/// [CmdError] Command dispatch errors
#[derive(displaydoc::Display, Debug)]
pub enum CmdError {
    /// invalid command
    Invalid,
    /// {command}: captures are not supported
    CapturesNotSupported { command: &'static str },
    /// {command}: `builtin`/`command` prefix is not supported
    BuiltinKeywordNotSupported { command: &'static str },
    /// parse error
    Parse,
    /// builtin failed
    BuiltinFailed,
    /// launch failed
    Launch,
    /// pipeline failed
    Pipeline,
    /// redirection failed
    Redirect,
    /// resolution error
    Resolve,
    /// nounset or parameter-error expansion failure, already reported once (task #798)
    FatalExpansion,
    /// cd failed
    Cd,
    /// cd: too many arguments
    CdTooManyArgs,
    /// {command}: too many arguments
    TooManyArgs { command: &'static str },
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
    // counts and parser-computed offsets (`brace_expand.rs`'s token span,
    // `bracket/eval.rs`'s parser-proven operand), a dispatch-completeness arm
    // (`getopts/diagnostic.rs`'s `Scan` shape, `bracket/eval.rs`'s absent operator), a
    // syscall errno with a proven set (`state/jobs/list.rs`'s `poll_stop_or_exit` and
    // its zero-timeout `poll`: EINTR is retried in place and a pidfd the job table holds
    // pins the task), a range proven by the guard above it (`exit.rs`'s `i32::try_from`
    // behind its `0..=255` `ensure!`), or the always-`Ok` mirror of a call that cannot
    // fail (`trap_exec.rs`'s `take_pending`, an atomic `swap`). The
    // alias-drift `get()` pair in `alias_expand/expand_at.rs` stays in range because
    // its drift counter is signed.
    // LESSONS: "Never hold a ForkCell borrow across a recursive call that re-borrows"
    // LESSONS: "A text-replacement drift counter must be signed when replacements can shrink"
    // Chore #565, re-verified #579: excluded from later respawns.
    Never,
    /// invalid {arg}
    InvalidArgument { arg: &'static str },
    /// {0}: unknown option '{1}'
    ShellOptionUnknown(&'static str, sys::ShortCStr),
    /// alias: '{name}': not found
    AliasNotFound { name: sys::ShortCStr },
    /// fd variable not set
    FdNotSet,
    /// shopt: --dirfd needs an fd variable: --dirfd %name
    ShoptDirfd,
    /// fd operation failed
    Fd,
    /// {name} is not an array
    NotAnArray { name: sys::ShortCStr },
    /// {name}[{index}]: index out of range
    ArrayIndexOutOfRange { name: sys::ShortCStr, index: usize },
    /// {0} {1}: '{2}' is not a byte count
    CaptureLimitBad(&'static str, &'static str, sys::ShortCStr),
    /// {0} {1}: '{2}' is not a job count
    JobLimitBad(&'static str, &'static str, sys::ShortCStr),
    /// job limit reached ({limit}); wait for a job to finish or raise the limit with `set --max-jobs <n>`
    TooManyJobs { limit: usize },
    /// hash: bad usage (hash [-lrdt] [-p pathname] [name ...])
    HashUsage,
    /// hash: failed to write to standard output
    HashWriteFailed,
    /// jobs: failed to write to standard output
    JobsWriteFailed,
    /// {0}: failed to write to standard output
    ListingWriteFailed(&'static str),
    /// {0}: '{1}': no such job
    NoSuchJob(&'static str, sys::ShortCStr),
    /// {0}: job has terminated
    // A job the resolver found but that has already terminated, still listed on
    // the same line it died on (the `fg`/`bg` gates): bash answers this at rc 1.
    // After a prompt boundary the report has forgotten the job, so a word that
    // names it is the resolver's `NoSuchJob` instead.
    JobTerminated(&'static str),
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
    /// [[ ]]: malformed expression (expected a string, `! EXPR`, `( EXPR )`,
    /// `A && B`, `A || B`, a `test` operator, or `A == pattern`)
    BracketUsage,
    /// [[ ]]: malformed ERE pattern (the `=~` right-hand side is not a valid
    /// extended regular expression)
    BracketRegexSyntax,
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
    /// trap: '{option}': invalid option
    TrapBadOption { option: sys::ShortCStr },
    /// trap: '{value}': invalid signal specification
    TrapBadCondition { value: sys::ShortCStr },
    /// trap: '{value}': cannot be trapped or reset
    TrapReservedSignal { value: sys::ShortCStr },
    /// trap: failed to set the signal disposition
    TrapSigaction,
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
    /// {0}: bad word specifier
    BadWordSpecifier(sys::ShortCStr),
    /// :s{0}: no previous substitution
    NoPreviousSubstitution(sys::ShortCStr),
}

impl core::error::Error for CmdError {}
