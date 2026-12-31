//! The `ParseError` enum; the facade (`error/parse.rs`) re-exports it and
//! implements `Error`. The `case` and `wait` families live in their own enums
//! beside this file and are forwarded by the `Case`/`Wait` variants, so every
//! message stays byte-identical.

pub(crate) mod case;
pub(crate) mod wait;

/// [ParseError] Parser errors
// Debug needed for impl Error (trait bound), not for display.
#[derive(displaydoc::Display, Debug)]
pub(crate) enum ParseError {
    /// unmatched quote
    UnbalancedQuote,
    /// unexpected end of input
    UnexpectedEof,
    /// invalid character
    InvalidChar { ch: u8 },
    #[displaydoc("{0}")]
    Case(case::CaseError),
    /// stray ';;' — it only separates 'case' clauses
    UnexpectedSemiSemi,
    /// array assignment is missing its closing ')'
    ArrayLiteralMissingCloseParen,
    /// redirection inside an array assignment
    ArrayLiteralRedirect,
    /// internal invariant violated
    // Truly never: the parse layer's words are NUL-free — every point that ingests
    // outside bytes owns its own variant — so no `from_vec`/`as_bytes` arm can fire,
    // every `get`/subslice bound is computed by the parser from the same slice, and
    // the `while_block.rs`, `detect.rs` and `array_literal.rs` arms are gated by their
    // callers' predicates.
    // LESSONS: "A NUL byte is reachable only at the entry points that ingest outside bytes"
    // Chore #565: excluded from later respawns.
    Never,
    /// not a valid octal number
    InvalidOctal,
    /// unexpected character in this context
    UnexpectedChar { ch: u8 },
    /// a line continuation joined a '(' to the preceding word
    LineContinuationParen,
    /// invalid redirect syntax
    InvalidRedirect,
    /// brace expansion produced too many words
    BraceExpansionTooManyWords,
    /// brace expansion nested too deeply; reduce the nesting of brace groups
    BraceExpansionTooDeep,
    /// break/continue takes at most one argument (a positive loop count)
    BreakContinueTakesAtMostOneArgument,
    /// break/continue count must be a positive integer
    LoopCountInvalid,
    /// return takes at most one argument
    ReturnTakesAtMostOneArgument,
    /// 'return' status must be an integer
    InvalidInt,
    /// function definition has an empty name
    FunctionEmptyName,
    /// function definition is missing a closing brace
    FunctionMissingCloseBrace,
    /// function definition body is empty
    FunctionEmptyBody,
    /// '{word}' is not a valid function name (a command substitution is not
    /// part of a definer word)
    FunctionNameWithSubstitution { word: sys::ShortCStr },
    /// '{word}' is not a valid identifier (a definer name cannot carry an
    /// expansion)
    DefinerNameNotAnIdentifier { word: sys::ShortCStr },
    /// '{word}' cannot be written between the function definer and its '{{'
    /// (a redirection belongs after the closing brace)
    FunctionRedirectBeforeBrace { word: sys::ShortCStr },
    /// group is missing a closing brace
    GroupMissingCloseBrace,
    /// group is empty
    GroupEmpty,
    /// subshell is missing a closing ')'
    SubshellMissingCloseParen,
    /// subshell is empty
    SubshellEmpty,
    /// subshell: unexpected word after ')'
    SubshellTrailingWord,
    /// expected ';' before '}}'
    ExpectedSemicolonBeforeCloseBrace,
    /// group: unexpected word after '}}'
    GroupTrailingWord,
    /// expected ';' before 'done'
    ExpectedSemicolonBeforeDone,
    /// expected ';' before 'fi'
    ExpectedSemicolonBeforeFi,
    /// 'then' body is empty
    EmptyThenBody,
    /// 'elif' body is empty
    EmptyElifBody,
    /// 'else' body is empty
    EmptyElseBody,
    /// 'do' body is empty
    EmptyDoBody,
    /// expected command
    ExpectedCommand,
    /// expected command after pipe
    ExpectedCommandAfterPipe,
    /// a '!' at a pipeline stage start — '!' negates a whole statement, not a stage
    UnexpectedNegationAfterPipe,
    /// expected command after '{op}'
    ExpectedCommandAfterOp { op: sys::ShortCStr },
    /// expected command before '{op}'
    ExpectedCommandBeforeOp { op: sys::ShortCStr },
    /// expected condition
    ExpectedCondition,
    /// expected 'do'
    ExpectedDo,
    /// expected 'done'
    ExpectedDone,
    /// expected 'for'
    ExpectedFor,
    /// expected 'in'
    ExpectedIn,
    /// expected variable name
    ExpectedVariableName,
    /// '{word}' is not a valid identifier (a for-variable name is letters, digits
    /// and underscore, not starting with a digit)
    ForNameNotAnIdentifier { word: sys::ShortCStr },
    /// '{word}' is not a valid identifier (a select-variable name is letters,
    /// digits and underscore, not starting with a digit)
    SelectNameNotAnIdentifier { word: sys::ShortCStr },
    /// expected word list
    ExpectedWordList,
    /// malformed case block
    MalformedCaseBlock,
    /// malformed group block
    MalformedGroupBlock,
    /// malformed if block
    MalformedIfBlock,
    /// missing condition
    MissingCondition,
    /// missing 'fi'
    MissingFi,
    /// missing 'then'
    MissingThen,
    /// missing 'then' after 'elif'
    MissingThenAfterElif,
    /// umask takes at most one argument
    UmaskTakesAtMostOneArgument,
    /// invalid umask option '{flag}' (expected -p, -S or --)
    InvalidUmaskOption { flag: sys::ShortCStr },
    /// invalid umask symbolic mode operator '{op}' (expected '+', '-' or '=')
    InvalidUmaskSymbolicOperator { op: sys::ShortCStr },
    /// invalid umask symbolic mode character '{ch}' (expected 'rwxXst' or 'ugo')
    InvalidUmaskSymbolicCharacter { ch: sys::ShortCStr },
    /// unexpected pipe
    UnexpectedPipe,
    /// capture syntax missing '%' before variable name
    CaptureMissingPercent,
    /// capture syntax has no variable name after '%'
    CaptureEmptyVar,
    /// malformed `wait` block
    MalformedWaitBlock,
    #[displaydoc("{0}")]
    Wait(wait::WaitError),
    /// here-doc/here-string: '{prefix}' is not a valid descriptor number (a decimal fd
    /// number in `0 ..= 2147483647`, as in `N>file`)
    InvalidRedirFdWord { prefix: sys::ShortCStr },
    /// arithmetic command must be `((expr))` with no trailing words
    MalformedArithCommand,
    /// conditional command must be `[[expr]]` with `]]` as a word of its own
    MalformedTestCommand,
    /// `for ((expr;expr;expr))` needs a closing `))`
    ArithForMissingCloseParen,
    /// `for ((expr;expr;expr))` needs exactly two `;` separators
    ArithForClauseCount,
    /// '{opener}' is missing its closing '{closer}'
    MissingBlockCloser {
        opener: sys::ShortCStr,
        closer: sys::ShortCStr,
    },
    /// '{closer}' must be followed by a separator (';', a newline, '&', '|') —
    /// unexpected word
    BlockTrailingWord { closer: sys::ShortCStr },
    /// stray '{closer}' — it closes no open block
    StrayCloser { closer: sys::ShortCStr },
}
