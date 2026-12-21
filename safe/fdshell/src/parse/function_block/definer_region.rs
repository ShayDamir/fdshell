// mutants: -C --lib -C --test -C function_keyword -- -E 'test(/^parse::function_block::/) | binary(function_keyword)'

//! The definer shape the parse dispatch rejects (task #368): the production
//! matches the statement, the word sitting in its name slot carries a `$( … )`
//! region, and such a word is never a name. The shape is the accepted
//! definer's (`parse::function_block`); the name rule is [`carries_region`].

use super::body_opener::opener;
use crate::keywords::carries_region;
use crate::parse::Token;
use crate::parse::word_quoted::{gated_word, keyword_word};
use sys::ShortCStr;

/// The name-slot word of a definition whose production matches and whose word
/// carries a region: reported, not run. Words the production does not match are
/// simple commands and keep running their words, and a word the quote gate
/// rejects is word data (task #247), so it is reported nowhere.
pub(crate) fn definer_with_region<'a>(tokens: &'a [Token], line: &[u8]) -> Option<&'a ShortCStr> {
    let slot = name_slot(tokens, line)?;
    let region = carries_region(slot.word.as_bytes().ok()?);
    (gated_word(slot, line) && region).then_some(&slot.word)
}

/// The word sitting in the production's name slot: word 1 of the
/// `function name [(]` pair, word 0 of the POSIX `name( )` pair — the two pairs
/// `parse::function_block` accepts, body opener included. `None` = the statement
/// does not match the production.
pub(super) fn name_slot<'a>(tokens: &'a [Token], line: &[u8]) -> Option<&'a Token> {
    // The opener test is the one search the production reads, so the `{` and the
    // `( … )` body spellings are covered by the same gate (task #802).
    let opened = opener(tokens, line).is_some();
    let (first, second) = (tokens.first()?, tokens.get(1)?);
    if keyword_word(first, line, b"function") {
        return opened.then_some(second);
    }
    (opened && first.word.ends_with(b"(") && second.span_word(b")")).then_some(first)
}
