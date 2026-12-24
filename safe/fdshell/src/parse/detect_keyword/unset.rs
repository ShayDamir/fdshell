// mutants: -C --lib -- -E 'test(/^parse::detect_keyword::/)'

//! `unset`'s option scan and operand list (tasks #290, #510): the leading words
//! are bash's option grammar ([`optparse`]), read on the words **as written** —
//! the tokenizer has already removed the quotes, so `unset "-f" x` is the option
//! and not a name, as in bash — and every word after them is a name; a word the
//! redirect owners classify is a redirection (POSIX #2.4).
//!
//! A leading `%` selects the fd namespace (`%name`, and the array-entry form
//! `%arr[%src]`); any other word is a **shell** variable name. The detector
//! validates nothing itself: bash validates nothing here either (`unset 1abc`,
//! `unset ""` are rc 0, the ones naming no variable silently), so an unbound name
//! is a run-time no-op. A rejection at this layer would be a statement-level loss
//! (LESSONS, task #290), and the invalid option is therefore **not** rejected
//! here: the scan's `Outcome` rides along to the run arm, which reports it where
//! bash reports it — a usage line at status 2, the script running on.

use crate::error::parse::ParseError;
use crate::optparse::{self, Outcome, Spec};
use crate::parse::Token;
use crate::parse::array_ref::{split_element_ref, split_subscript};
use crate::parse::line::{ParsedLine, UnsetTarget};
use crate::parse::statement_redirect;
use alloc::vec;
use alloc::vec::Vec;
use error_stack::Report;
use sys::ShortCStr;

/// What this keyword accepts: bash's optstring `fvn`, the name its message
/// carries, and the usage line bash renders from that same optstring — so the
/// table and the message cannot drift. The run arm reads this same table for
/// [`optparse::rejected_message`], which is why it lives here and not there.
pub(crate) static SPEC: Spec = Spec {
    letters: b"fvn",
    name: b"unset",
    usage: b"unset [-f] [-v] [-n] [name ...]",
    help: None,
};

/// Parse `unset`'s statement, token 0 being the keyword itself. The option scan
/// decides which words are options; the rest are the statement's **data words**:
/// a word the redirect owners classify is a redirection, not a name (POSIX #2.4,
/// `parse::statement_redirect`), and the `%`-capture arm is deliberately not
/// consulted here — a `%` word is an operand.
pub(crate) fn detect(tokens: &[Token], line: &[u8]) -> Result<ParsedLine, Report<ParseError>> {
    let (words, redirects) = statement_redirect::collect_data_words(tokens, line)?;
    let options = optparse::scan(&written(&words), &SPEC);
    let targets = targets_of(&words, &options);
    Ok(ParsedLine::Unset {
        options,
        targets,
        redirects,
    })
}

/// The word list the scan reads: the data words as the tokenizer wrote them,
/// quotes removed — which is why a quoted `"-f"` is the option here, as in bash,
/// whose `internal_getopt` runs after quote removal.
fn written(words: &[ShortCStr]) -> Vec<&[u8]> {
    words
        .iter()
        .map(|word| word.as_bytes().unwrap_or(&[]))
        .collect()
}

/// The operand list: every word from where the scan stopped. A rejected letter
/// leaves it **empty** — bash unsets nothing when it refuses the option word.
fn targets_of(words: &[ShortCStr], options: &Outcome) -> Vec<UnsetTarget> {
    let Outcome::Accepted { operands_from, .. } = options else {
        return vec![];
    };
    words
        .get(*operands_from..)
        .unwrap_or(&[])
        .iter()
        .map(target)
        .collect()
}

/// One operand word: `%`-prefixed words name the fd namespace, everything else
/// is a shell variable — or one **element** of the shell string array when its
/// tail is a subscript (task #532). A malformed array tail stays a plain fd name
/// (`%arr[conn]`), the rule this keyword has always had, and so does a plain word
/// whose tail does not parse: bash validates no operand, so an unparsable tail is
/// a name that unsets nothing.
fn target(word: &ShortCStr) -> UnsetTarget {
    let Some(name) = word.strip_prefix(b"%") else {
        return match split_subscript(word) {
            Some((name, subscript)) => UnsetTarget::ArrayEntry { name, subscript },
            None => UnsetTarget::Var(word.clone()),
        };
    };
    match split_element_ref(&name) {
        Some((var, source)) => UnsetTarget::FdArrayEntry { var, source },
        None => UnsetTarget::Fd(name),
    }
}

#[cfg(test)]
mod tests;
