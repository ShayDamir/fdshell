//! File descriptor resolution errors (redirect/resolve.rs, substitute/).

use sys::ShortCStr;

/// [ResolveError] FD resolution errors
#[derive(displaydoc::Display, Debug)]
pub(crate) enum ResolveError {
    /// variable or file reference not found
    RefNotFound,
    /// {var}: {word}
    ParamNullOrNotSet { var: ShortCStr, word: ShortCStr },
    /// {var}: unbound variable
    UnboundVariable { var: ShortCStr },
    /// {var}: invalid indirect expansion
    InvalidIndirect { var: ShortCStr },
    /// {var}: invalid variable name
    InvalidVariableName { var: ShortCStr },
    /// {var}: cannot assign in this way
    CannotAssign { var: ShortCStr },
    /// NUL byte in variable name
    NulByte,
    /// NUL byte in command-substitution output
    SubstNul,
    /// prompt command substitution was killed by a signal or by its timeout; the prompt drew what it printed
    PromptRunKilled,
    /// unclosed subexpression parenthesis
    UnclosedParen,
    /// unclosed backtick command substitution
    UnclosedBacktick,
    /// process substitution: the pipe could not be created; close descriptors
    /// you no longer need and retry
    ProcSubstPipe,
    /// process substitution: the body could not be started; close descriptors
    /// or processes you no longer need and retry
    ProcSubstFork,
    /// index or value too large for type
    TooLarge,
    /// arithmetic expression has a syntax error
    ArithSyntax,
    /// division or modulo by zero in arithmetic expression
    ArithDivZero,
    /// command substitution inside an arithmetic expression failed
    ArithSubst,
    /// arithmetic expression nested too deeply; reduce the nesting of $((...)) expansions
    ArithTooDeep,
    /// variable {var} is not an integer
    ArithNotInteger { var: ShortCStr },
    /// variable {var} refers to itself (circular reference)
    ArithCircular { var: ShortCStr },
    /// substring expression < 0: the negative length reaches past the offset;
    /// shorten the length or move the offset
    SubstringNegative,
    /// no match: {word}
    GlobNoMatch { word: ShortCStr },
    /// resolution failed
    Resolve,
    /// impossible error state (should never occur)
    // Truly never: the `write!`/`push_byte` arms can only fail on a NUL, and every
    // written value is a number (`$$`, `$!`, `$#`, `$?`, an fd number, a length)
    // or a span already cleared at the ingestion point — `substitute/mask.rs` is
    // where the shell's own bytes answer `NulByte` and a child's captured output
    // answers `SubstNul`, and so does `arith/expand.rs`'s capture splice for an
    // arithmetic body; `arith/binop.rs`'s arm is dispatch completeness and
    // `param_op/pattern.rs`/`glob.rs` are bounds/bookkeeping. The `from_vec` arms of
    // the #745/#746 operators (`param_op/subst/anchor.rs`, `param_op/subst/replace.rs`,
    // `param_op/transform/attrs.rs`, `param_op/transform/escape.rs`,
    // `param_op/transform/quote.rs`) rebuild bytes of a value those same ingestion
    // points already cleared, and every `i64::try_from` is a `usize` length behind the
    // allocation bound (`param_op/substring.rs`, `array_fields/op/slice.rs`). Pinned by
    // `arith/tests.rs::arith_binop_rejects_non_binary_ops`.
    // LESSONS: "A NUL byte is reachable only at the entry points that ingest outside bytes"
    // Chore #565, re-verified #579: excluded from later respawns.
    Never,
}

impl core::error::Error for ResolveError {}
