// mutants: -C --lib -- -E 'test(/^parse::array_literal::/)'

//! The array-assignment word `name=(w1 w2 …)` (task #422): the region assembly
//! at the **token** level, and the two types the runtime reads.
//!
//! The tokenizer keeps `m=(1` as one word and emits the `)` as its own separator
//! token, so the region is assembled here, where the whole statement's tokens
//! already are — exactly where `envassign::collect_all` builds its statements.
//! Nothing in the tokenizer or the `case` clause scan moves: the byte/token
//! agreement of LESSONS ("the byte- and token-level scans must agree") is what
//! task #300 pinned, and this module only reads the tokens it is handed.
//!
//! The arm claims a statement of array-assignment words **and redirections**
//! (task #612, POSIX #2.4): a word the redirect owners classify is a
//! redirection of the statement, not a word that ends its claim.

pub(crate) mod words;

use alloc::vec::Vec;

use crate::error::parse::ParseError;
use crate::mask::MaskBit;
use crate::parse::Token;
use crate::parse::line::ParsedLine;
use crate::parse::statement_redirect;
use crate::redirect::RedirectDef;
use error_stack::{Report, bail};
use sys::ShortCStr;

use words::{WordRef, all_array, closes, push};

/// One word of an array literal, kept exactly as the tokenizer produced it: text,
/// mask, spans and the fully-quoted flag travel together (the parallel plumbing
/// of `parse.rs`), because the runtime expands every element word through the
/// ordinary per-word pipeline.
#[cfg_attr(test, derive(Debug, PartialEq))]
#[derive(Clone)]
pub(crate) struct ArrayWord {
    pub(crate) text: ShortCStr,
    pub(crate) mask: Vec<MaskBit>,
    pub(crate) spans: Vec<usize>,
    pub(crate) quoted: bool,
}

/// One `name=(…)` word: the name as written (`+=` marked, the sign not part of
/// it) and the region's words, in the order they were written.
#[cfg_attr(test, derive(Debug, PartialEq))]
#[derive(Clone)]
pub(crate) struct ArrayAssign {
    pub(crate) name: ShortCStr,
    pub(crate) append: bool,
    pub(crate) elements: Vec<ArrayWord>,
}

/// The `parse::detect` arm, before `envassign`'s walk: `Some` when the whole
/// statement (up to the first `;`) is array-assignment words and redirections,
/// `None` as soon as a word is neither — a mixed statement is `envassign`'s, and
/// so is a scoped prefix (`a=(1 2) echo hi`, pinned as measured). Outside a
/// region the shared owners decide first (task #612), so `a=(1) >f` is this arm's
/// with one redirect; inside a region every word stays an element **except**
/// a word the redirect owners classify, which is this arm's parse error
/// (task #778).
pub(crate) fn detect(
    tokens: &[Token],
    line: &[u8],
) -> Result<Option<ParsedLine>, Report<ParseError>> {
    let mut assigns: Vec<ArrayAssign> = Vec::new();
    let mut redirects: Vec<RedirectDef> = Vec::new();
    let mut open: Option<ArrayAssign> = None;
    let mut i = 0;
    while i < tokens.len() {
        let tok = tokens.get(i).ok_or(ParseError::Never)?;
        if tok.span_word(b";") {
            break;
        }
        if let Some(assign) = open.as_mut() {
            if absorb(assign, tokens, i, line)? {
                assigns.push(open.take().ok_or(ParseError::Never)?);
            }
            i += 1;
            continue;
        }
        match statement_redirect::def_at(tokens, i, line)? {
            Some((defs, extra)) => {
                redirects.extend(defs);
                i += 1 + extra;
            }
            None => match tok.open_word() {
                Some(opened) => {
                    open = Some(opened);
                    i += 1;
                }
                // A word that is neither ends the arm's claim: the statement is
                // the walk `detect` is called from's, exactly as it was.
                None => return Ok(None),
            },
        }
    }
    if open.is_some() {
        // The region is bounded by the statement, so an unclosed one is this
        // arm's own report (bash rejects the shape at rc 2, task #422).
        bail!(ParseError::ArrayLiteralMissingCloseParen);
    }
    Ok(all_array(&assigns).map(|assigns| ParsedLine::AssignArray { assigns, redirects }))
}

/// One token inside a region: `true` when it ends the region, `false` after it
/// was pushed as an element. The end test is [`closes`] — the word's own `)`
/// bytes **and** an unquoted mask bit, so a quoted or escaped `)` is word data
/// (the byte/token agreement task #300 pinned, extended by task #800 R6).
/// A word the redirect owners classify is neither: nothing inside a region
/// is a statement redirection, so it is this arm's parse error (task #778).
fn absorb(
    open: &mut ArrayAssign,
    tokens: &[Token],
    i: usize,
    line: &[u8],
) -> Result<bool, Report<ParseError>> {
    let tok = tokens.get(i).ok_or(ParseError::Never)?;
    let word = WordRef::of_token(tok);
    if closes(&word) {
        return Ok(true);
    }
    if statement_redirect::def_at(tokens, i, line)?.is_some() {
        bail!(ParseError::ArrayLiteralRedirect);
    }
    push(open, &word);
    Ok(false)
}

#[cfg(test)]
mod tests;
