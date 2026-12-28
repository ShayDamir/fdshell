// mutants: --include-test fdshell --include-test brace_expand

//! The token positions bash keeps literal during brace expansion: the
//! assignment word, case words and patterns, here-string words, heredoc
//! delimiters (both the operator word and the terminating delimiter line), and
//! a `[[ … ]]` body ([`super::bracket`], task #756 — bash brace-expands nothing
//! inside a conditional command).
//! Redirect words are *not* protected: bash brace-expands them too, and an
//! operand that expands to a number of **non-empty** words other than one is
//! its `ambiguous redirect` (POSIX XCU 2.7 `worddef`, rc 1, nothing opened) —
//! the rule `brace_expand/redirect_guard.rs` applies to the operand region,
//! while a one-word operand (`>{a}`, `>'{a,b}'`) is expanded and opened.

use crate::parse::{Token, delimiter_token_indices, literal_indices, word_indices};
use crate::scan::heredoc::body_regions;
use alloc::vec::Vec;

/// The indices of tokens that must not be brace-expanded.
pub(super) fn protected(line: &[u8], tokens: &[Token]) -> Vec<usize> {
    let mut out: Vec<usize> = Vec::new();
    if is_assignment(tokens) {
        out.push(0);
    }
    for i in literal_indices(tokens, line) {
        out.push(i);
    }
    for i in word_indices(line, tokens) {
        out.push(i);
    }
    for i in delimiter_token_indices(line, tokens) {
        out.push(i);
    }
    for i in super::bracket::bracket(line, tokens) {
        out.push(i);
    }
    for i in heredoc_terminator_indices(line, tokens) {
        out.push(i);
    }
    out
}

/// The heredoc terminating delimiter lines: the body regions blank the body
/// but not the terminating line, so it survives tokenization as an ordinary
/// word. It is heredoc structure, never a command word, so it stays literal.
fn heredoc_terminator_indices(line: &[u8], tokens: &[Token]) -> Vec<usize> {
    let mut out: Vec<usize> = Vec::new();
    let mut cursor = 0usize;
    for (_start, end) in body_regions(line) {
        // Tokens are start-sorted and the regions ascend, so one forward
        // cursor suffices: a token starting before `end` can never be the
        // terminator (`terminator_word` needs `end..ts`).
        while tokens.get(cursor).is_some_and(|t| t.start < end) {
            cursor += 1;
        }
        if let Some(tok) = tokens.get(cursor)
            && terminator_word(line, end, tok.start)
        {
            out.push(cursor);
        }
    }
    out
}

/// Whether the token at `ts` is the terminator line's word: it follows the
/// body-region end `end` across leading tabs only (the `<<-` form indents the
/// terminator). A blank terminator line is followed by a real statement
/// across a newline, so it still matches nothing.
fn terminator_word(line: &[u8], end: usize, ts: usize) -> bool {
    line.get(end..ts)
        .is_some_and(|gap| gap.iter().all(|&b| b == b'\t'))
}

/// The first token is an assignment word (`name=...` with a non-empty name);
/// bash applies no brace expansion to assignment words.
fn is_assignment(tokens: &[Token]) -> bool {
    tokens.first().is_some_and(|Token { word: t, .. }| {
        t.split_once_byte(b'=')
            .is_some_and(|(lhs, _)| !lhs.is_empty())
    })
}
