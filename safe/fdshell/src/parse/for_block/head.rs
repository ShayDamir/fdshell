// mutants: -C --lib -- -E 'test(/^parse::for_block::/)'

//! The **head** of a `for` block (task #439): the `for` keyword, its variable
//! name, and the `in` that opens the word list. POSIX #2.9.1 makes that `in`
//! **optional** (task #416): a clause without it is `for name`, and its list is
//! the positional parameters. The slot behind the name holds the clause
//! terminator **or** — task #521, only for this wordless clause — the clause
//! keyword `do`, POSIX's empty `newline_list`, which bash accepts (and the
//! caller's [`crate::parse::semi::Term::SemiOrEmpty`] is the same fact). The
//! head is the whole `for [name [in]]` prefix, and its errors are the parse
//! contract of that prefix (`ExpectedFor`, `ExpectedVariableName`, `ExpectedIn`,
//! `ForNameNotAnIdentifier` — STYLE.md §4; `ExpectedIn` is now the error of a
//! word sitting where the optional `in` would be); the word list, the body and
//! the closer walk stay with [`super::tokens_to_for`], the only caller.

use crate::error::parse::ParseError;
use crate::ident;
use crate::parse::Token;
use crate::parse::word_quoted::{keyword_word, slot_rejects};
use builtins::error::Suggestion;
use error_stack::{Report, ResultExt, ensure};
use sys::ShortCStr;

/// The slot behind the name of a wordless `for` clause: the span-gated `;` of
/// `semi/preceded.rs`'s `Term::Semi` (task #247), **or** the clause keyword
/// `do` — POSIX #2.9.1's `newline_list` is optional here and bash accepts it
/// empty (task #521). Both halves keep their own gate (`span_word` /
/// `keyword_word`), so a quoted `";"` or `"do"` word is word data and stays
/// `ExpectedIn`.
fn closes_the_wordless_clause(tok: &Token, line: &[u8]) -> bool {
    tok.span_word(b";") || keyword_word(tok, line, b"do")
}

/// The name slot's rule (task #166): bash judges the word **as written** — its raw
/// span — so `for "xy"`, `for x\y`, `for x-y`, `for 1abc` and the empty name are
/// its `` `x-y': not a valid identifier `` rows, while `xy`, `x_1`, `_x` and the
/// reserved words that land in the slot (`if`, `in`, `done`) are plain identifiers
/// and pass. A `%`-prefixed name is fdshell's fd-array spelling and keeps its own
/// rule (README, "File descriptor variables"), so `for %x in %arr` still runs.
fn check_name_slot(tok: &Token, line: &[u8], name: &ShortCStr) -> Result<(), Report<ParseError>> {
    if name.starts_with(b"%") {
        return Ok(());
    }
    // A control operator sitting in the name slot is the tokenizer-shape family
    // (`for & do …`), whose pinned answer is to keep the word and run; the name
    // rule judges words that are words.
    let owns_nothing = |_w: &[u8]| false;
    if slot_rejects(tok, line, &owns_nothing) {
        return Ok(());
    }
    let written = written_as_it_stands(tok, line)?;
    if ident::is_valid_identifier(written.as_bytes().unwrap_or(&[])) {
        return Ok(());
    }
    let report = Report::new(ParseError::ForNameNotAnIdentifier { word: written });
    Err(report.attach_opaque(Suggestion(
        "spell the loop variable with letters, digits and underscore, not starting with a digit",
    )))
}

/// The word **as written**: the token's raw span, which is what bash puts in its
/// report (`"xy"` with its quotes, `x\y` with its backslash).
fn written_as_it_stands(tok: &Token, line: &[u8]) -> Result<ShortCStr, Report<ParseError>> {
    let Token { start, end, .. } = tok;
    let span = line.get(*start..*end).ok_or(ParseError::Never)?;
    ShortCStr::from_vec(span.to_vec()).change_context(ParseError::Never)
}

/// The `for` head: check the `for` keyword, take the variable name, and find
/// the `in` that opens the word list.
///
/// Returns the variable word and the index of the `in` token — the index the
/// caller measures its `do` search and its word list from — or `None` when the
/// clause has no `in` (task #416): POSIX makes the `in compound-list` optional,
/// and bash then reads `"$@"`, so the caller takes the list from the positional
/// parameters. `line` is the block text the tokens index into, so `keyword_word`
/// can tell a real `in` from a quoted word (`for x in "in"`, task #293).
pub(super) fn head(
    tokens: &[Token],
    line: &[u8],
) -> Result<(ShortCStr, Option<usize>), Report<ParseError>> {
    ensure!(
        tokens
            .first()
            .is_some_and(|Token { word: t, .. }| t.eq_bytes(b"for")),
        ParseError::ExpectedFor
    );
    let slot = tokens.get(1).ok_or(ParseError::ExpectedVariableName)?;
    let var = slot.word.clone();
    check_name_slot(slot, line, &var)?;
    let Some(in_pos) = tokens
        .iter()
        .skip(2)
        .position(|tok| keyword_word(tok, line, b"in"))
    else {
        // The optional-`in` clause is `for name` and nothing else: the slot
        // behind the name holds the clause terminator, or the clause keyword
        // `do` with POSIX's `newline_list` left empty (task #521, the
        // predicate). Any word there is `ExpectedIn` (`for i 1 2`, `for i "in"`,
        // `for i "do"`, `for i &`, a quoted `";"`, bash rc 2).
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
