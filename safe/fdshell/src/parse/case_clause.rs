// mutants: --include-test fdshell --include-test case

pub(crate) mod extract;
pub(crate) mod pattern;
mod patterns;
pub(crate) mod stray;
pub(crate) mod terminator;

use super::Token;
use crate::error::parse::ParseError;
use crate::parse::semi::HeredocStructure;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use sys::ScriptText;

pub struct CaseClause {
    /// The clause's `|`-separated patterns, each with its own quote mask.
    pub patterns: Vec<pattern::Pattern>,
    pub body: ScriptText,
    /// What the clause's terminator says happens after this clause ran
    /// ([`terminator`]: `;;` stops, `;&` runs the next clause, `;;&` tests the
    /// next clause's patterns against the same word).
    pub terminator: terminator::Terminator,
}
pub fn parse_clauses(
    tokens: &[Token],
    start: usize,
    esac_idx: usize,
    text: &ScriptText,
) -> Result<Vec<CaseClause>, Report<ParseError>> {
    let line = text.as_bytes().change_context(ParseError::Never)?;
    // One structure for every clause (task #837): the `A` clause walks
    // below would each rescan the statement otherwise.
    let structure = HeredocStructure::for_tokens(line, tokens);
    let mut clauses = Vec::new();
    let mut pos = start;
    // The previous clause's terminator: a `;&`/`;;&` whose `&` is glued to
    // this clause's first pattern word leaves the resume on the `&word`
    // token, and the pattern walk takes the `&` off (task #859).
    let mut prev_terminator: Option<terminator::Terminator> = None;
    while pos < esac_idx {
        if tokens.get(pos).is_some_and(|tok| tok.span_word(b";")) {
            pos += 1;
            continue;
        }
        let strip_amp = matches!(
            prev_terminator,
            Some(terminator::Terminator::RunNext | terminator::Terminator::Retest)
        );
        let patterns = patterns::collect_patterns(tokens, line, &mut pos, esac_idx, strip_amp)?;
        let (body, terminator, next_pos) = extract::body(tokens, text, pos, esac_idx, &structure)?;
        clauses.push(CaseClause {
            patterns,
            body,
            terminator,
        });
        prev_terminator = Some(terminator);
        pos = next_pos;
    }
    Ok(clauses)
}

#[cfg(test)]
mod tests;
