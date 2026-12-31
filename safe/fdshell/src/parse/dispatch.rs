// mutants: --test-lib

use super::{
    Token, block_tail, case_block, for_block, function_block, group_block, if_block,
    select_block::tokens_to_select, subshell_block, wait_block, while_block::tokens_to_loop,
    word_quoted::keyword_word,
};
use crate::error::parse::ParseError;
use crate::parse::line::ParsedLine;
use builtins::error::Suggestion;
use error_stack::{Report, ResultExt};
use sys::ScriptText;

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
    if function_block::is_function_def(raw, line) {
        // A name slot carrying an expansion is bash's `` `a$b': not a valid
        // identifier `` at parse time (task #166): the byte scan claims the word,
        // the definer rule refuses it, and nothing runs.
        if let Some(word) = function_block::invalid_name(raw, line) {
            let report = Report::new(ParseError::DefinerNameNotAnIdentifier { word });
            return Err(report.attach_opaque(Suggestion(
                "spell the definer name without a `$`, e.g. f() { … }",
            )));
        }
        // POSIX #2.9 puts the `{` right behind the definer words, so a
        // redirection written in between is bash's syntax error at rc 2 and a
        // report here (task #433). The gate runs **before** the builder, so on
        // `f() <<E { }` the prefix message wins over the empty body's; both rows
        // are pinned, and a plain word in the prefix keeps the documented
        // leniency (task #247).
        if let Some(word) = function_block::redirect_before_the_brace(raw, line)? {
            let report =
                Report::new(ParseError::FunctionRedirectBeforeBrace { word: word.clone() });
            return Err(report.attach_opaque(Suggestion(
                "write the `{` right after the definer; a redirection belongs after the closing brace",
            )));
        }
        return Ok(Some(ParsedLine::Function(
            function_block::tokens_to_function(raw, text)?,
        )));
    }
    // A word the definer production matches but whose name slot carries a
    // `$( … )` region is bash's `` `x': not a valid identifier `` at parse time
    // (task #368), so fdshell reports it here instead of running the words.
    if let Some(word) = function_block::definer_with_region(raw, line) {
        let report = Report::new(ParseError::FunctionNameWithSubstitution { word: word.clone() });
        return Err(report.attach_opaque(Suggestion(
            "spell the definer without a substitution, e.g. f() { … }",
        )));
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
