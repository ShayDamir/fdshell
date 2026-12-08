// mutants: -C --lib -- -E 'test(/^parse::detect_keyword::/)'

//! `unset`'s operand list (task #290): every **data** word after the keyword is
//! a name; a word the redirect owners classify is a redirection (POSIX #2.4).
//!
//! A leading `%` selects the fd namespace (`%name`, and the array-entry form
//! `%arr[%src]`); any other word is a **shell** variable name, the spelling
//! POSIX `unset name…` takes. The detector validates nothing itself: bash 5.3.9
//! validates nothing here (`unset 1abc`, `unset a-b`, `unset ""`, `unset 1`,
//! `unset -x`, `unset -v v` are all rc 0, the ones naming no variable silently),
//! so every data word is a target and an unbound name is a run-time no-op. A
//! rejection at this layer would be a statement-level loss (LESSONS, task #290).
//! The `Report` the signature carries comes from the shared classifier's owners
//! (a bare operator with no operand), never from this module's own rule.

use crate::error::parse::ParseError;
use crate::parse::Token;
use crate::parse::array_ref::split_element_ref;
use crate::parse::line::{ParsedLine, UnsetTarget};
use crate::parse::statement_redirect;
use error_stack::Report;
use sys::ShortCStr;

/// Parse `unset`'s operands, token 0 being the keyword itself. The operand list
/// is the statement's **data words**: a word the redirect owners classify is a
/// redirection, not a name (POSIX #2.4, `parse::statement_redirect`), and the
/// `%`-capture arm is deliberately not consulted — a `%` word is an operand here.
pub(crate) fn detect(tokens: &[Token], line: &[u8]) -> Result<ParsedLine, Report<ParseError>> {
    let (words, redirects) = statement_redirect::collect_data_words(tokens, line)?;
    let targets = words.iter().map(target).collect();
    Ok(ParsedLine::Unset { targets, redirects })
}

/// One operand word: `%`-prefixed words name the fd namespace, everything else
/// is a shell variable. A malformed array tail stays a plain fd name
/// (`%arr[conn]`), the rule this keyword has always had.
fn target(word: &ShortCStr) -> UnsetTarget {
    let Some(name) = word.strip_prefix(b"%") else {
        return UnsetTarget::Var(word.clone());
    };
    match split_element_ref(&name) {
        Some((var, source)) => UnsetTarget::FdArrayEntry { var, source },
        None => UnsetTarget::Fd(name),
    }
}

#[cfg(test)]
mod tests;
