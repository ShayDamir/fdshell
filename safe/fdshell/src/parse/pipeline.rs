// mutants: --include-test fdshell --include-test pipeline

use super::Token;
use crate::error::parse::ParseError;
use crate::parse::heredoc::HeredocBody;
use crate::parse::semi::{HeredocStructure, closing_keyword_index};
use crate::parse::subshell_block;
use crate::parse::word_quoted::keyword_word;
use crate::parse::{ParsedLine, Pipeline, Stage, pipe_token_span};
use alloc::vec::Vec;
use error_stack::{Report, ensure};
use sys::Position;
use sys::ScriptText;

mod stage;

/// Parse a pipeline from `raw`, prepending `initial` stages (empty for an
/// ordinary pipeline; one keyword stage for a `[[ … ]]` / `((expr))`
/// first stage, `parse::keyword_pipeline`).
pub fn parse_pipeline(
    mut stages: Vec<Stage>,
    raw: &[Token],
    line: &[u8],
    specs: &[HeredocBody],
    set_at: Position,
    text: &ScriptText,
) -> Result<ParsedLine, Report<ParseError>> {
    let mut start = 0;
    let mut spec_at = 0;
    let mut i = 0;
    while i < raw.len() {
        let tok = raw.get(i).ok_or(ParseError::Never)?;
        if !inside_stage_text(raw, line, start, i) && pipe_token_span(line, tok.start, tok.end) {
            ensure!(i != start, ParseError::UnexpectedPipe);
            stages.push(stage::parse_stage(
                raw,
                line,
                specs,
                &mut spec_at,
                start..i,
                set_at,
                text,
            )?);
            start = i + 1;
        }
        i += 1;
    }
    ensure!(start < raw.len(), ParseError::ExpectedCommandAfterPipe);
    stages.push(stage::parse_stage(
        raw,
        line,
        specs,
        &mut spec_at,
        start..raw.len(),
        set_at,
        text,
    )?);
    Ok(ParsedLine::Pipeline(Pipeline { stages }))
}

/// Whether the token at `i` is **the stage's own text** rather than a split, so the
/// pipe written there never separates stages: a stage that opens with the group's `{`
/// is one unit — its closing brace is the parse layer's shared group closer rule
/// ([`closing_keyword_index`], the same one `group_block` reads), and every pipe inside
/// the braces is the body's own (`echo a | { echo b | cat; } | wc -l`, task #186). A
/// stage that opens with the subshell's `(` is one unit the same way (task #749): its
/// closer is the subshell family's depth walk
/// ([`subshell_block::closing_paren`]), so a pipe inside the parens is the stage's
/// own (`( echo a | cat ) | wc -l`). The openers' *own* word rule is the quoted-span
/// gate [`keyword_word`], so a quoted `"{"` or `"("` stage opens nothing, and the
/// stage's opener word is never a split either.
fn inside_stage_text(raw: &[Token], line: &[u8], start: usize, i: usize) -> bool {
    let Some(opener) = raw.get(start) else {
        return false;
    };
    if i == start {
        return false;
    }
    let slice = raw.get(start..).unwrap_or(&[]);
    let close = if keyword_word(opener, line, b"{") {
        // One walk, so the structure is built locally for `slice` (task
        // #837) — only here, since this probe runs once per token.
        let structure = HeredocStructure::for_tokens(line, slice);
        closing_keyword_index(slice, line, &structure)
    } else if keyword_word(opener, line, b"(") {
        subshell_block::closing_paren(slice, line, 0)
    } else {
        return false;
    };
    close.is_some_and(|close| i <= start + close)
}

#[cfg(test)]
mod tests;
