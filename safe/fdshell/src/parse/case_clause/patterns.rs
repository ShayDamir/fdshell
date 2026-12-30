// mutants: --include-test fdshell --include-test case

//! The `|`-separated pattern walk of one `case` clause: the pattern list, up to
//! and including the `)` that ends it (POSIX 2.9.4.3's `( pattern-list )`).

use super::pattern;
use crate::error::parse::{CaseError, ParseError};
use crate::parse::Token;
use crate::parse::pipe_token_span;
use crate::parse::semi::trim_semi;
use crate::parse::word_quoted::operator_word;
use alloc::vec::Vec;
use error_stack::{Report, bail, ensure};

/// The words the pattern list **owns** as its own separators: the `|` that
/// separates patterns, the optional leading `(` (POSIX 2.9.4.3, task #334), the `)`
/// that closes the list, and the `;` whose pair separates clauses — `;;`, `;&` and
/// `;;&` are the same rows spelled by two tokens, and the **clause-terminator**
/// position decides them in `terminator::kind_at` (task #420), which is the scan and
/// the kind of one glued pair. The empty word is quoted word data
/// (task #336's gate). What the ONE predicate is left with is `&`, `&&` and `||`:
/// an operator word in a pattern slot, which bash rejects (task #495) — and the
/// pattern it leaves is empty, so [`CaseError::EmptyPattern`] answers.
fn owns(w: &[u8]) -> bool {
    matches!(w, b"" | b";" | b"(" | b")" | b"|")
}

/// Collect the `|`-separated patterns of one clause, up to and including `)`.
/// Advances `pos` past the closing paren.
///
/// The clause's first token goes through [`Token::take_open_paren`] first, so
/// the pattern list starts behind bash's optional leading `(` (POSIX 2.9.4.3's
/// `( pattern-list )`, task #334). When `strip_amp` holds — the previous
/// clause ended with a `;&`/`;;&` terminator whose `&` is glued to this
/// clause's first pattern word — the first token goes through
/// [`Token::take_amp_prefix`] instead, taking the terminator's `&` off.
///
/// The separator tests read **raw spans**, never the token text. The `|` is
/// [`pipe_token_span`]'s — task #261's ONE pipe-token predicate: a pipe token's
/// span is exactly one `|` byte, while quote removal makes a `"|"`, a `'|'` and
/// an escaped `\|` word tokens whose *text* is `|`. `)`, `;` and `;;` keep task
/// #336's [`Token::span_word`] gate (its rule for a separator word in general), so a
/// quoted `")"` / `"|"` / `";"` is **pattern text**: `case x in a"|"b)` is the
/// one pattern `a|b`, and a leading `";"` is a pattern word, never the skip.
///
/// The **paren** ends the pattern list, not the position: a clause whose `)` is
/// the token right before `esac` is a clause with an empty body
/// (`case x in a) esac`, bash rc 0, and the multi-line spelling reaches the same
/// walk through the newline's `;` token), so only a pattern list that never
/// reaches its `)` is the missing-paren shape (`case x in a esac`,
/// `case x in echo yes;; esac`).
///
/// A token that **is** an operator word (task #524) is not pattern text either: the
/// walk reads it through the ONE predicate [`operator_word`] with [`owns`] as its
/// data, and what comes back is bash's syntax error — `case x in & ) echo hit ;; esac`
/// and `case x in a && b) echo m;; esac` both stop at rc 2 there, at fdshell's house
/// rc 1.
pub(super) fn collect_patterns(
    tokens: &[Token],
    line: &[u8],
    pos: &mut usize,
    esac_idx: usize,
    strip_amp: bool,
) -> Result<Vec<pattern::Pattern>, Report<ParseError>> {
    let mut patterns = Vec::new();
    let mut current_pattern = Vec::new();
    let mut closed_paren = false;
    // One token, one byte, the clause's **first** token only: `((a*))` keeps its
    // second `(`, and a `(` written behind a `|` (`z|(a)`) is pattern text.
    if let Some(opened) = tokens.get(*pos).and_then(Token::take_open_paren) {
        current_pattern.extend(opened);
        *pos += 1;
    }
    // The `&` of a glued `;&`/`;;&` terminator, taken off the clause's
    // first pattern word: the resume landed on the `&word` token, and the
    // walk reads the pattern behind the `&` (task #859).
    if strip_amp && let Some(opened) = tokens.get(*pos).and_then(Token::take_amp_prefix) {
        current_pattern.extend(opened);
        *pos += 1;
    }
    while *pos <= esac_idx {
        let Some(tok @ Token { start, end, .. }) = tokens.get(*pos) else {
            break;
        };
        if tok.span_word(b")") {
            *pos += 1;
            closed_paren = true;
            break;
        }
        if pipe_token_span(line, *start, *end) {
            if current_pattern.is_empty() {
                bail!(ParseError::Case(CaseError::EmptyPattern));
            }
            patterns.push(pattern::join(trim_semi(&current_pattern)));
            current_pattern.clear();
            *pos += 1;
        } else {
            // An operator word this position does not own is the operator, not
            // pattern text (task #495): bash's pattern list is words only and its
            // parser fails at the operator word — here the `&` of `case x in & )`.
            if operator_word(tok, line, &owns).is_some() {
                bail!(ParseError::Case(CaseError::EmptyPattern));
            }
            current_pattern.push(tok.clone());
            *pos += 1;
        }
    }
    ensure!(closed_paren, ParseError::Case(CaseError::MissingCloseParen));
    if current_pattern.is_empty() && patterns.is_empty() {
        bail!(ParseError::Case(CaseError::EmptyPattern));
    }
    if !current_pattern.is_empty() {
        patterns.push(pattern::join(trim_semi(&current_pattern)));
    }
    Ok(patterns)
}
