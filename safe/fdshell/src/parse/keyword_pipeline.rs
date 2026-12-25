// mutants: -C --lib -C --test -C pipeline -- -E 'test(/^parse::/) | binary(pipeline)'

//! A `[[ … ]]` / `((expr))` statement followed by ` | …` as a pipeline
//! whose first stage is that command (task #823). The `detect` arms find
//! the closer and report the pipeline-first outcome; this builder turns
//! it into a `Pipeline` by parsing the tail as an ordinary pipeline and
//! prepending the keyword stage, exactly as `block_tail::pipe` does for
//! keyword blocks — so the child re-enters `run::run_parsed` and the
//! `PIPESTATUS` / `$?` / errexit behaviour falls out of the run layer.

use crate::error::parse::ParseError;
use crate::parse::line::ParsedLine;
use crate::parse::pipeline;
use crate::parse::{BlockStage, Stage, heredoc, token};
use alloc::vec;
use error_stack::{Report, ResultExt};
use sys::ScriptText;

/// Build the pipeline for a pipeline-first keyword statement: stage 0 is
/// the keyword command sliced verbatim to its closer, the tail (past the
/// pipe) is tokenized, laid out for heredocs and parsed as a pipeline
/// with stage 0 prepended. `tail_start` is the byte just past the closer.
pub(crate) fn build(
    text: &ScriptText,
    line: &[u8],
    parsed: ParsedLine,
    tail_start: usize,
) -> Result<ParsedLine, Report<ParseError>> {
    let after = after_pipe(line, tail_start);
    let tail_text = text
        .subslice(after, line.len().saturating_sub(after))
        .ok_or(ParseError::Never)?;
    let tail_line = tail_text.as_bytes().change_context(ParseError::Never)?;
    let raw = token::tokenize_statement(tail_line)?;
    let heredocs = heredoc::layout(tail_line, &raw)?;
    let lead = line
        .iter()
        .take_while(|&&b| b.is_ascii_whitespace())
        .count();
    let first = Stage::Block(BlockStage {
        parsed,
        text: text
            .subslice(lead, tail_start.saturating_sub(lead))
            .ok_or(ParseError::Never)?,
    });
    pipeline::parse_pipeline(
        vec![first],
        &raw,
        tail_line,
        &heredocs,
        tail_text.start,
        &tail_text,
    )
}

/// The byte just past the pipe: skip the whitespace behind the closer,
/// then the `|` the `detect` arms classified (never `||` or `|&`).
fn after_pipe(line: &[u8], tail_start: usize) -> usize {
    let pipe = tail_start
        + line
            .get(tail_start..)
            .unwrap_or(&[])
            .iter()
            .take_while(|&&b| b.is_ascii_whitespace())
            .count();
    pipe + 1
}

#[cfg(test)]
mod tests;
