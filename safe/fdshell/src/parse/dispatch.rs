// mutants: --test-lib

use super::{
    Token, block_tail, case_block, for_block, group_block, if_block,
    select_block::tokens_to_select, subshell_block, wait_block, while_block::tokens_to_loop,
    word_quoted::keyword_word,
};
use crate::error::parse::ParseError;
use crate::parse::line::ParsedLine;
use error_stack::{Report, ResultExt};
use sys::ScriptText;

mod definer;

/// Dispatch on a `name() { … }` opener or a leading block keyword
/// (`{`/`case`/`if`/`for`/`select`/`while`/`until`), returning `None` for an ordinary
/// command. A keyword word written with quote bytes (`'if'`, `""case`) is a
/// command word, never a block opener (POSIX §2.9.1, task #247) — the gate is
/// [`keyword_word`], the same quoted-span rule `keywords::keyword_delta`
/// applies to the block openers and closers it scores.
pub(super) fn dispatch_keyword(
    raw: &[Token],
    text: &ScriptText,
) -> Result<Option<ParsedLine>, Report<ParseError>> {
    let line = text.as_bytes().change_context(ParseError::Never)?;
    if let Some(parsed) = definer::check_definer(raw, text)? {
        return Ok(Some(parsed));
    }
    let is = |kw: &[u8]| raw.first().is_some_and(|tok| keyword_word(tok, line, kw));
    if is(b"{") {
        // A pipe behind the `}` makes the whole statement a pipeline whose first
        // stage is the group (task #186), so the group arm yields to the pipeline
        // arm **before** building: the group's own tail rule
        // (`group_block/tail.rs`) refuses the pipe, and the walk answers that
        // question for the family. The definer's brace arm stays as it is.
        if block_tail::pipe::tail_starts_a_pipeline(b"}", raw, text)? {
            return Ok(None);
        }
        return Ok(Some(ParsedLine::Group(group_block::tokens_to_group(
            raw, text,
        )?)));
    }
    if is(b"(") {
        // A pipe behind the `)` makes the whole statement a pipeline whose first
        // stage is the subshell (task #749, the `{` arm's shape), so the subshell
        // arm yields to the pipeline arm **before** building: the family's depth
        // walk locates the `)` and [`block_tail::pipe`]'s tail walk answers the
        // pipe, and `tokens_to_subshell`'s own tail rule stays the pinned refusal
        // the handoff rides. A quoted `"("` is a word (the `keyword_word` gate).
        if block_tail::pipe::subshell_tail_starts_a_pipeline(raw, text)? {
            return Ok(None);
        }
        return Ok(Some(ParsedLine::Subshell(
            subshell_block::tokens_to_subshell(raw, text)?,
        )));
    }
    if is(b"case") {
        return Ok(Some(ParsedLine::Case(case_block::tokens_to_case(
            raw, text,
        )?)));
    }
    if is(b"if") {
        return Ok(Some(ParsedLine::If(if_block::tokens_to_if(raw, text)?)));
    }
    if is(b"for") {
        // The arithmetic `for ((expr;expr;expr))` is measured on raw bytes:
        // the token layer has already split the region's `)` and read its `|`
        // as a pipe, so the clauses are unrecoverable here.
        if let Some(block) = for_block::arith::detect(raw, text)? {
            return Ok(Some(ParsedLine::ArithFor(block)));
        }
        return Ok(Some(ParsedLine::For(for_block::tokens_to_for(raw, text)?)));
    }
    if is(b"select") {
        return Ok(Some(ParsedLine::Select(tokens_to_select(raw, text)?)));
    }
    if is(b"wait") && wait_block::is_block(raw, text) {
        return Ok(Some(ParsedLine::Wait(wait_block::tokens_to_wait(
            raw, text,
        )?)));
    }
    if is(b"while") {
        return Ok(Some(ParsedLine::While(tokens_to_loop(
            raw, b"while", text,
        )?)));
    }
    if is(b"until") {
        return Ok(Some(ParsedLine::Until(tokens_to_loop(
            raw, b"until", text,
        )?)));
    }
    Ok(None)
}
