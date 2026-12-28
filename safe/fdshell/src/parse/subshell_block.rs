// mutants: --include-test fdshell --include-test subshell

//! The `( … )` subshell command (POSIX #2.9.3): the body text to run in a
//! **forked child**, the redirections written after the closing paren, and the
//! background flag a bare `&` behind the closer sets. Mirrors
//! [`crate::parse::group_block`] shape for shape (task #316) — the group is the
//! template at every layer — with the token-level paren pair in place of the
//! brace closer: the tokenizer emits `(` at a **word start** and `)` alike as
//! separator tokens (task #750), so the closer scan counts the opener words —
//! `opens_with_open_paren` **or** the array arm's `open_word` — against `)`
//! words, gated on the walk's block depth (a `(` glued inside a word stays a
//! word byte: `f(`, `m=(1`, `((`).

use super::Token;
use super::cond_bodies::all_regions;
use super::cond_bodies::claimed_regions;
use super::part_text::part_text;
use super::semi::HeredocStructure;
use super::semi::block_body;
use super::semi::token_range;
use crate::error::parse::ParseError;
use crate::parse::group_block::tail::command_tail;
use crate::redirect::RedirectDef;
use alloc::vec::Vec;
pub(crate) use closing::closing_paren;
use error_stack::{Report, ResultExt};
use sys::ScriptText;

mod closing;
mod tail;

/// The `( … )` subshell command: the body text to run in the forked child, the
/// redirections written after the closing paren, and the background flag a bare
/// `&` behind the closer sets.
#[cfg_attr(test, derive(Debug))]
pub struct SubshellBlock {
    pub body: ScriptText,
    pub redirects: Vec<RedirectDef>,
    pub background: bool,
}

/// Parse the subshell tokens: the body between the parens and the trailing
/// redirections. The opener is token 0's business — [`crate::parse::dispatch`]'s
/// `keyword_word` gate owns it — so the scan starts at token 1 with the depth
/// the opener already gave.
pub(crate) fn tokens_to_subshell(
    tokens: &[Token],
    text: &ScriptText,
) -> Result<SubshellBlock, Report<ParseError>> {
    let line = text.as_bytes().change_context(ParseError::Never)?;
    // One structure for the body validation and `part_text` (task #837);
    // `closing_paren` builds its own for its single walk.
    let structure = HeredocStructure::for_tokens(line, tokens);
    let close = closing_paren(tokens, line, 0).ok_or(ParseError::SubshellMissingCloseParen)?;
    let body_tokens = tokens.get(1..close).ok_or(ParseError::Never)?;
    // POSIX #2.9.3's `compound_list` must be non-empty, and the emptiness test
    // is [`block_body`]'s, shared with every block arm (the task #305
    // template). Unlike the group's `}`, the closer needs **no** terminator in
    // front of it: `( echo a )` is bash's own spelling.
    let trimmed = block_body(body_tokens, line, ParseError::SubshellEmpty, &structure, 1)?;
    // The **extension** discriminator, at arm granularity (the pair
    // `parse/part_text` applies) — the group builder's rule, task #305.
    let regions = claimed_regions(text, body_tokens);
    let extension = regions
        .first()
        .is_some_and(|&(start, _)| !(start..token_range(body_tokens).1).is_empty());
    let body = part_text(
        text,
        if extension { body_tokens } else { trimmed },
        &structure,
    )?;
    // The tail cut is the group builder's (task #187's append mode, keyed on
    // the line's regions by task #710): an appended region's heredoc structure
    // is not something the subshell's own text wrote after `)`.
    let tail_regions = all_regions(text, tokens);
    let tail_tokens = command_tail(
        tokens.get(close + 1..).unwrap_or(&[]),
        &tail_regions,
        !extension,
    );
    let (redirects, background) = tail::redirects(&tail_tokens, text)?;
    Ok(SubshellBlock {
        body,
        redirects,
        background,
    })
}

#[cfg(test)]
mod tests;
