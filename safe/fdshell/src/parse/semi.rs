// mutants: --include-test fdshell --include-test semi_semi

use super::Token;
use crate::error::parse::ParseError;
use crate::mask::MaskBit;
use alloc::vec::Vec;
use error_stack::Report;
use sys::ScriptText;
use sys::ShortCStr;

mod closing;
mod gap;
mod preceded;
mod semisemi;
mod trim;

pub(crate) use closing::{
    HeredocStructure, List, closing_keyword_index, glue_at, list_closing_keyword_index_from,
    terminator_tail, up_to_closing, walk_until,
};
pub(crate) use gap::{gap_run, gap_run_at_end, semi_byte};
pub(crate) use preceded::{
    Term, amp_semi, ensure_before_closer, find_preceded_by, is_closer_predecessor,
};
pub(crate) use semisemi::{first_stray, pair_at_byte};
pub(crate) use trim::{
    block_body, block_condition, body_end, condition_background, trim_body, trim_condition,
    trim_semi,
};

/// The joined word of `tokens` **with its mask and zero-byte span list**: the
/// space inserted between two tokens takes an unquoted bit and every token byte
/// keeps its own (so a token that opens a quote region keeps its region start),
/// so the mask stays parallel to the text (task #269: a joined
/// word that is substituted later needs the mask of the whole join). Spans
/// travel with the mask (task #321): each token's span indices shift by the
/// join offset accumulated before it. Call sites take the join's **text** as
/// `try_join_masked(tokens).0` (`case_block`, `case_clause::join`), so the
/// space-insertion rule lives in exactly one place — the word, its mask and
/// its spans can never drift apart.
pub(crate) fn try_join_masked(tokens: &[Token]) -> (ShortCStr, Vec<MaskBit>, Vec<usize>) {
    let mut out = ShortCStr::new();
    let mut mask = Vec::new();
    let mut spans = Vec::new();
    for Token {
        word: t,
        mask: t_mask,
        spans: t_spans,
        ..
    } in tokens
    {
        let offset = out.len();
        if !out.is_empty() {
            out.push(c" ");
            mask.push(MaskBit::Unquoted);
        }
        out.push(t);
        mask.extend(t_mask.iter().copied());
        spans.extend(t_spans.iter().map(|&i| offset + i));
    }
    (out, mask, spans)
}

/// A verbatim subslice of `text` covering the given tokens' byte ranges.
pub(crate) fn verbatim(
    text: &ScriptText,
    tokens: &[Token],
) -> Result<ScriptText, Report<ParseError>> {
    let (off, end) = token_range(tokens);
    let t = text.subslice(off, end - off).ok_or(ParseError::Never)?;
    Ok(t)
}

/// The verbatim text of `tokens[from..to]` as a trimmed condition slice
/// ([`block_condition`]); `err` when the range is absent **or the trimmed
/// condition is empty** (task #299: bash rejects an empty `if`/`elif` condition
/// rc 2). Lives here so `parse/if_block` keeps its own budget (task #298 moved
/// it out of the `if` builder).
pub(crate) fn span_verbatim(
    text: &ScriptText,
    tokens: &[Token],
    from: usize,
    to: usize,
    line: &[u8],
    err: ParseError,
    structure: &HeredocStructure,
) -> Result<ScriptText, Report<ParseError>> {
    let Some(slice) = tokens.get(from..to) else {
        return Err(err.into());
    };
    // `slice` starts at `from` in the list `structure` was built for.
    verbatim(text, block_condition(slice, line, err, structure, from)?)
}

/// Byte range `(start, end)` covered by the first and last tokens, or `(0, 0)`.
pub(crate) fn token_range(tokens: &[Token]) -> (usize, usize) {
    match (tokens.first(), tokens.last()) {
        (Some(f), Some(l)) => (f.start, l.end),
        _ => (0, 0),
    }
}

#[cfg(test)]
mod tests;
