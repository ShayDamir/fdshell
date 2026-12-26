// mutants: -C --lib -C --test -C loops -C --test -C backslash -C --test -C cond_blocks -- -E 'test(/^parse::/) | binary(loops) | binary(backslash) | binary(cond_blocks)'

//! Statement tokenization: the heredoc-aware entry point of the tokenizer.

use super::super::Token;
use crate::error::parse::ParseError;
use alloc::vec::Vec;
use error_stack::Report;

mod mask;

pub(crate) use mask::HeredocMask;

/// Tokenize a statement whose heredoc bodies are opaque: body bytes
/// arrive as spaces through the tokenizer's iterator, so arbitrary
/// body bytes — including unbalanced quotes — never break
/// tokenization. Byte offsets are preserved.
///
/// A delimiter (terminator) line is heredoc structure too, and it travels
/// **inside** the statement text (`cond/part.rs::reconstruct` appends the
/// bodies to the command bytes). Its *syntax* bytes are masked, so a
/// terminator shaped like a command line — `a <<b`, `a|b`, `a$(b`, `a"b` —
/// contributes no operator, no pipe, no substitution and no unbalanced quote to
/// the parse of the statement that carries it. Its **words stay**: every text
/// slice of the block machinery measures its extent by tokens
/// (`parse/semi.rs::verbatim`, `token_range`), so masking the whole line would
/// truncate the verbatim slice at the terminator's start and destroy the
/// append-mode body+terminator text. The newline stays for the same reason: the
/// `;` token it yields is what keeps the statement behind a terminator a
/// separate statement. The byte-level partner of this rule is
/// `scan::heredoc::operator_count_opaque` (the two counts must agree, LESSONS).
pub(crate) fn tokenize_statement(line: &[u8]) -> Result<Vec<Token>, Report<ParseError>> {
    let Some(mask) = HeredocMask::build(line) else {
        return super::tokenize(line);
    };
    super::run_masked(line, &mask)
}

/// A byte the tokenizer reads as syntax: a POSIX metacharacter, a quote
/// operator, an expansion/escape trigger, or fdshell's `%` capture marker.
/// `{`/`}` are deliberately **not** listed: brace expansion runs on the
/// original text in `brace_expand`, where the terminator protection
/// (`brace_expand/protect::terminator_word`) already applies, and blanking a
/// brace here would change the token text that protection matches.
/// `pub(super)` for the byte-set pin in `token/tests.rs`.
pub(super) fn is_structural(b: u8) -> bool {
    matches!(
        b,
        b';' | b'&'
            | b'('
            | b')'
            | b'<'
            | b'>'
            | b'|'
            | b'$'
            | b'`'
            | b'"'
            | b'\''
            | b'\\'
            | b'#'
            | b'~'
            | b'%'
            | b' '
            | b'\t'
    )
}
