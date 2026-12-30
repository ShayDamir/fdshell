// mutants: --include-test fdshell --include-test semi_semi

//! The closing-keyword search of `parse/semi.rs`, gated by the shared
//! command-position rule (task #236) and the `case`/`for` word-list rule (task
//! #273, [`List`]); the word rules it reads live in [`word`], and the walk they
//! feed in [`walk`] — shared with the `case` clause walk (task #418), whose only
//! difference is its stop predicate. [`List`] decides the walk's **seed** place
//! as well as its word rule (task #522): a `for` walk starts inside the word
//! list, the seed the byte-level scan already gives the run, so every word
//! behind the opener — the name slot included — is list data.

mod index;
mod walk;
mod word;

#[cfg(test)]
pub(crate) use index::list_closing_keyword_index;
pub(crate) use index::{closing_keyword_index, list_closing_keyword_index_from};
pub(crate) use walk::terminator_tail::terminator_tail;
pub(crate) use walk::walk_until;
pub(crate) use word::{HeredocStructure, List, glue_at};

use super::Token;
use crate::error::parse::ParseError;
use crate::keywords::Closer;
use error_stack::{Report, bail};

/// The block's tokens up to and including its closing keyword; `err` when the
/// walk never empties its pairing. `open` is the closer this block requires
/// (task #309), so the walk bails out with the builder's own message instead of
/// ending at a closer of another kind. In a single-line block the heredoc bodies
/// sit in the block text **after** the closer, so the tokens past it are body
/// data, not block structure: every block builder truncates with this one rule,
/// and the word-list rule of a builder that owns a list goes in with it.
pub(crate) fn up_to_closing<'a>(
    tokens: &'a [Token],
    line: &[u8],
    open: Closer,
    list: List,
    err: ParseError,
    structure: &HeredocStructure,
) -> Result<&'a [Token], Report<ParseError>> {
    let Some(idx) = index::closing_index(tokens, line, open, list, structure) else {
        bail!(err);
    };
    Ok(tokens.get(..=idx).ok_or(err)?)
}

#[cfg(test)]
mod tests;
