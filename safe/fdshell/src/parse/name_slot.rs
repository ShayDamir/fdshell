// mutants: --test-lib

//! The name slot of a word-list loop head (`for`, `select`): bash judges the
//! word **as written** — its raw span — so `for "xy"`, `for x\y`, `for x-y`,
//! `for 1abc` and the empty name are its `` `x-y': not a valid identifier ``
//! rows, while `xy`, `x_1`, `_x` and the reserved words that land in the slot
//! (`if`, `in`, `done`) are plain identifiers and pass. The fd-array spelling
//! `for %x` keeps its own rule (README, "File descriptor variables"), so
//! `allow_fd_array` is the one difference between the two loops: `select`
//! binds a string only, and `%x` is a name the identifier rule refuses.
//!
//! A control operator sitting in the name slot is the tokenizer-shape family
//! (`for & do …`), whose pinned answer is to keep the word and run; the name
//! rule judges words that are words.

use crate::error::parse::ParseError;
use crate::ident;
use crate::parse::Token;
use crate::parse::word_quoted::slot_rejects;
use builtins::error::Suggestion;
use error_stack::{Report, ResultExt};
use sys::ShortCStr;

/// Judge the name slot. `error` builds the loop's own
/// `…NameNotAnIdentifier` variant for the word as written, and the suggestion
/// travels with the report (STYLE.md §4.8).
pub(crate) fn check_name_slot(
    tok: &Token,
    line: &[u8],
    name: &ShortCStr,
    allow_fd_array: bool,
    error: fn(ShortCStr) -> ParseError,
) -> Result<(), Report<ParseError>> {
    if allow_fd_array && name.starts_with(b"%") {
        return Ok(());
    }
    let owns_nothing = |_w: &[u8]| false;
    if slot_rejects(tok, line, &owns_nothing) {
        return Ok(());
    }
    let written = written_as_it_stands(tok, line)?;
    if ident::is_valid_identifier(written.as_bytes().unwrap_or(&[])) {
        return Ok(());
    }
    let report = Report::new(error(written));
    Err(report.attach_opaque(Suggestion(
        "spell the loop variable with letters, digits and underscore, not starting with a digit",
    )))
}

/// The word **as written**: the token's raw span, which is what bash puts in its
/// report (`"xy"` with its quotes, `x\y` with its backslash).
fn written_as_it_stands(tok: &Token, line: &[u8]) -> Result<ShortCStr, Report<ParseError>> {
    let Token { start, end, .. } = tok;
    let span = line.get(*start..*end).ok_or(ParseError::Never)?;
    ShortCStr::from_slice(span).change_context(ParseError::Never)
}
