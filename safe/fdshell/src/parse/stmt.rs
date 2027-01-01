// mutants: --test-lib

//! The statement parse chain: from one line's bytes to a `ParsedLine`.
//!
//! The order of the detection arms is the contract, not an implementation
//! detail: `((…))` and `[[…]]` must be recognized on the raw bytes *before*
//! tokenizing (docs/lessons/ `#351`), and `tokenize_statement`'s blanking contract
//! (docs/lessons/ `#311`) is what the keyword, `time` and heredoc arms then rely
//! on.

use crate::error::parse::ParseError;
use crate::parse::{ParsedLine, Token, pipe_token_span};
use crate::parse::{
    arith_cmd, block_tail, bracket_cmd, command, detect, dispatch, heredoc, keyword_close,
    keyword_pipeline, negated, pipeline, time_block, token,
};
use alloc::vec::Vec;
use error_stack::Report;
use sys::ScriptText;

/// Parse one statement: the arithmetic- and conditional-command, keyword,
/// `time` and heredoc arms in order, then a pipeline or a single command. The
/// keyword arm yields to the pipeline arm when the closer-tail family says the
/// block's tail starts a pipeline (task #490, `parse::block_tail::pipe`), so
/// `for … done | cat` is read as the pipeline bash reads and the block becomes
/// its first stage.
pub(crate) fn parse_statement(
    text: &ScriptText,
    line: &[u8],
) -> Result<ParsedLine, Report<ParseError>> {
    // The `!` wrapper precedes the pre-tokenize arms: `! [[ … ]]` and
    // `! ((…))` negate the whole command, so they must not reach the arms
    // that would parse them bare (task #96).
    if let Some(pl) = negated::detect(text, line)? {
        return Ok(pl);
    }
    if let Some(hit) = arith_cmd::detect(text, line)? {
        return resolve_keyword_hit(hit, text, line);
    }
    if let Some(hit) = bracket_cmd::detect(text, line)? {
        return resolve_keyword_hit(hit, text, line);
    }
    let raw = token::tokenize_statement(line)?;

    if let Some(pl) = detect::detect(&raw, line)? {
        return Ok(pl);
    }

    if let Some(pl) = dispatch::dispatch_keyword(&raw, text)? {
        if block_tail::pipe::starts_a_pipeline(&pl, &raw, text)? {
            let heredocs = heredoc::layout(line, &raw)?;
            return pipeline::parse_pipeline(Vec::new(), &raw, line, &heredocs, text.start, text);
        }
        return Ok(pl);
    }

    if let Some(pl) = time_block::detect(&raw, text)? {
        return Ok(pl);
    }

    let heredocs = heredoc::layout(line, &raw)?;

    if has_pipe(&raw, line) {
        return pipeline::parse_pipeline(Vec::new(), &raw, line, &heredocs, text.start, text);
    }

    Ok(ParsedLine::Cmd(command::parse_command(
        &raw, line, &heredocs, text.start,
    )?))
}

/// Resolve a `[[ … ]]` / `((expr))` detection: the plain command as-is, or
/// the pipeline-first outcome through `keyword_pipeline::build` (task #823).
fn resolve_keyword_hit(
    hit: keyword_close::Detect,
    text: &ScriptText,
    line: &[u8],
) -> Result<ParsedLine, Report<ParseError>> {
    match hit {
        keyword_close::Detect::Plain(parsed) => Ok(parsed),
        keyword_close::Detect::PipelineFirst { parsed, tail_start } => {
            keyword_pipeline::build(text, line, parsed, tail_start)
        }
    }
}

/// True when a raw token covers a pipe byte, i.e. the statement is a pipeline.
fn has_pipe(raw: &[Token], line: &[u8]) -> bool {
    raw.iter()
        .any(|Token { start, end, .. }| pipe_token_span(line, *start, *end))
}
