// mutants: --test-lib

//! The **head** of a `select` block: its variable name and the `in` that opens
//! the word list (the `select` keyword itself is the dispatch gate, see
//! [`head`]). POSIX #2.9.1 makes that `in`
//! **optional**: a clause without it is `select name`, and its list is the
//! positional parameters. The slot behind the name holds the clause
//! terminator **or** — only for this wordless clause — the clause keyword
//! `do`, POSIX's empty `newline_list`, which bash accepts (and the caller's
//! [`crate::parse::semi::Term::SemiOrEmpty`] is the same fact). The name
//! slot's rule is the shared [`crate::parse::name_slot`] with the fd-array
//! spelling refused: `select %x` binds a string only, so `%x` is a name the
//! identifier rule rejects. The word list, the body and the closer walk stay
//! with [`super::tokens_to_select`], the only caller.

use crate::error::parse::ParseError;
use crate::parse::Token;
use crate::parse::name_slot;
use crate::parse::word_quoted::keyword_word;
use error_stack::{Report, ensure};
use sys::ShortCStr;

/// The slot behind the name of a wordless `select` clause: the span-gated `;`
/// of `semi/preceded.rs`'s `Term::Semi` (task #247), **or** the clause keyword
/// `do` — POSIX #2.9.1's `newline_list` is optional here and bash accepts it
/// empty. Both halves keep their own gate (`span_word` / `keyword_word`), so
/// a quoted `";"` or `"do"` word is word data and stays `ExpectedIn`.
fn closes_the_wordless_clause(tok: &Token, line: &[u8]) -> bool {
    tok.span_word(b";") || keyword_word(tok, line, b"do")
}

/// The `select` head: take the variable name and find the `in` that opens the
/// word list. The `select` keyword itself is the dispatch gate
/// (`parse/dispatch.rs` calls here only after `is(b"select")`), so there is no
/// `ExpectedSelect` check to repeat.
///
/// Returns the variable word and the index of the `in` token — the index the
/// caller measures its `do` search and its word list from — or `None` when the
/// clause has no `in`: POSIX makes the `in compound-list` optional, and bash
/// then reads `"$@"`, so the caller takes the list from the positional
/// parameters. `line` is the block text the tokens index into, so
/// `keyword_word` can tell a real `in` from a quoted word.
pub(super) fn head(
    tokens: &[Token],
    line: &[u8],
) -> Result<(ShortCStr, Option<usize>), Report<ParseError>> {
    let slot = tokens.get(1).ok_or(ParseError::ExpectedVariableName)?;
    let var = slot.word.clone();
    name_slot::check_name_slot(slot, line, &var, false, |word| {
        ParseError::SelectNameNotAnIdentifier { word }
    })?;
    let Some(in_pos) = tokens
        .iter()
        .skip(2)
        .position(|tok| keyword_word(tok, line, b"in"))
    else {
        // The optional-`in` clause is `select name` and nothing else: the
        // slot behind the name holds the clause terminator, or the clause
        // keyword `do` with POSIX's `newline_list` left empty (the
        // predicate). Any word there is `ExpectedIn` (`select i 1 2`,
        // `select i "in"`, `select i "do"`, `select i &`, a quoted `";"`,
        // bash rc 2).
        ensure!(
            tokens
                .get(2)
                .is_some_and(|tok| closes_the_wordless_clause(tok, line)),
            ParseError::ExpectedIn
        );
        return Ok((var, None));
    };
    Ok((var, Some(in_pos + 2)))
}
