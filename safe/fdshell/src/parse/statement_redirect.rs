// mutants: -C --lib -- -E 'test(/^parse::/)'

//! The statement detectors' tail classifier (POSIX #2.4: a redirection belongs
//! to every simple command, and the assignment, `unset` and `umask` statements
//! are simple commands). A redirect word written inside one of those statements
//! is a **redirection**, not one of the statement's own words.
//!
//! The classifier adds no rule of its own — no operator vocabulary, no quoting
//! gate — it asks the owners: `parse_bg_redirect`, `parse_here_string` and
//! `parse_redirect`, in `collect_tail`'s order, so every gate is inherited and
//! `umask '>x'` stays word data for free. Two arms deliberately stay out: the
//! `<<` here-doc arm (the statement detectors run before `parse::stmt` computes
//! `heredoc::layout`'s specs, so this walk has nothing to hand it) and the `%`
//! capture arm (a `%` word is `unset`'s operand, a documented feature). For the
//! `&>` family only a **path** answer is taken: the statement variants carry a
//! redirect list and nothing else, and bash's own answer for the pidvar
//! spelling (`unset x &>&job`) is a syntax error.

use crate::error::parse::ParseError;
use crate::parse::Token;
use crate::parse::bg_redirect::parse_bg_redirect;
use crate::parse::classify::parse_redirect;
use crate::parse::here_string::parse_here_string;
use crate::redirect::RedirectDef;
use alloc::vec;
use alloc::vec::Vec;
use error_stack::Report;
use sys::ShortCStr;

/// Split the statement's words (token 0 is its keyword) into the data words the
/// detector owns and the redirections the owners classify. The walk stops at the
/// separator token, the shared rule of `collect_tail` and `envassign::collect_all`.
pub(crate) fn collect_data_words(
    tokens: &[Token],
    line: &[u8],
) -> Result<(Vec<ShortCStr>, Vec<RedirectDef>), Report<ParseError>> {
    let mut words = Vec::new();
    let mut defs = Vec::new();
    let mut i = 1;
    while let Some(tok) = tokens.get(i) {
        if tok.span_word(b";") {
            break;
        }
        let consumed = match def_at(tokens, i, line)? {
            Some((redirects, extra)) => {
                defs.extend(redirects);
                extra
            }
            None => {
                words.push(tok.word.clone());
                0
            }
        };
        i += 1 + consumed;
    }
    Ok((words, defs))
}

/// The owners' answer for token `i`: its redirections and the number of
/// following tokens the operator consumes; `None` when the token is word data.
/// `pub(crate)` so the array arm's walk asks the same owners per token instead of
/// re-deriving the rule (task #612).
pub(crate) fn def_at(
    tokens: &[Token],
    i: usize,
    line: &[u8],
) -> Result<Option<(Vec<RedirectDef>, usize)>, Report<ParseError>> {
    if let Some((bg, extra)) = parse_bg_redirect(tokens, i)? {
        // A pidvar/bg_force answer carries no redirect list, so the word stays data.
        if bg.pidvar.is_some() {
            return Ok(None);
        }
        return Ok(Some((bg.redirects, extra)));
    }
    if let Some((def, extra)) = parse_here_string(line, tokens, i)? {
        return Ok(Some((vec![def], extra)));
    }
    if let Some((def, extra)) = parse_redirect(tokens, i)? {
        return Ok(Some((vec![def], extra)));
    }
    Ok(None)
}
