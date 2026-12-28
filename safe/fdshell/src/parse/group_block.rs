// mutants: --include-test fdshell --include-test group

use super::Token;
use super::cond_bodies::{all_regions, claimed_regions};
use super::part_text::part_text;
use super::semi::{HeredocStructure, block_body, closing_keyword_index, token_range};
use super::value_spans;
use crate::error::parse::ParseError;
use crate::redirect::RedirectDef;
use alloc::borrow::Cow;
use alloc::vec;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt, ensure};
use sys::ScriptText;

mod comment;
pub(crate) mod tail;

/// The `{ …; }` group command (POSIX #1.2): the body text to run in the
/// current shell, the redirections written after the closing brace, and the
/// background flag a bare `&` behind the closer sets (task #188).
#[cfg_attr(test, derive(Debug))]
pub struct GroupBlock {
    pub body: ScriptText,
    pub redirects: Vec<RedirectDef>,
    pub background: bool,
}

/// Parse the group tokens: the body between the braces, the required list
/// terminator (`;`, newline or the plain `&`) before `}`, and the trailing
/// redirections.
pub(crate) fn tokens_to_group(
    tokens: &[Token],
    text: &ScriptText,
) -> Result<GroupBlock, Report<ParseError>> {
    let opens_with_brace = tokens
        .first()
        .is_some_and(|Token { word: t, .. }| t.eq_bytes(b"{"));
    ensure!(opens_with_brace, ParseError::MalformedGroupBlock);
    let line = text.as_bytes().change_context(ParseError::Never)?;
    // One structure for the whole group (task #837).
    let structure = HeredocStructure::for_tokens(line, tokens);
    let s = &structure;
    let close = closing_keyword_index(tokens, line, s).ok_or(ParseError::GroupMissingCloseBrace)?;
    let body_tokens = tokens.get(1..close).ok_or(ParseError::Never)?;
    // POSIX #1.2's `compound_list` must be non-empty, and the emptiness test is
    // [`block_body`]'s, shared with every block arm (the task #305 template).
    let trimmed = block_body(body_tokens, line, ParseError::GroupEmpty, s, 1)?;
    // POSIX #1.2: `}` must be preceded by a command-list terminator, read through
    // the shared closer-predecessor set `semi::preceded` — so the terminator after a
    // **compound command** is optional at the group too (task #301's rule, adopted
    // here for task #425). The tokenizer emits a `;` token for a newline, so `{ echo a`
    // newline `}` is accepted, and the plain `&` backgrounds the body's last statement
    // (task #354: `{ echo hi & }`). `closing_keyword_index` skips token 0 (the
    // `{`), so `close` is never 0. The body's last **word** is a predecessor as well
    // once its line is closed by a `#` comment — bash's brace grammar reads the newline
    // that ends such a comment as the terminator (task #404; the group arm's own half
    // of the rule, kept out of the shared set).
    let before_close = close.saturating_sub(1);
    ensure!(
        comment::terminates_closer(tokens, line, before_close),
        ParseError::ExpectedSemicolonBeforeCloseBrace
    );
    // The **extension** discriminator, at arm granularity (the pair
    // `parse/part_text` applies): a region that starts **inside** the group's own
    // text is part of the body slice's bytes, and the slice's last token is what
    // makes the verbatim slice cover it — trimming the bracketing `;` there would
    // cut the region out of the body text. Every other mode (no operator at all,
    // or **append**, where `part_text` re-attaches the region bytes behind the
    // slice) takes the trimmed slice, the `semi::trim_body` rule task #305 pins
    // for the definer body.
    let regions = claimed_regions(text, body_tokens);
    let extension = regions
        .first()
        .is_some_and(|&(start, _)| !(start..token_range(body_tokens).1).is_empty());
    let body = part_text(text, if extension { body_tokens } else { trimmed }, s)?;
    // A body region's words are blanked by the tokenizer (task #266) and a
    // terminator line's words are not, so an appended region leaves heredoc
    // **structure** in the tail; `tail::command_tail` cuts it off, and the tail
    // analysis sees only what the group's own text wrote after `}`. The cut reads
    // the **line's** regions, not the slice's claim: the run layer hands this
    // builder the reconstructed text, so a *tail* operator's regions (task #187)
    // sit behind `}` too, and a stage's head heredoc is written before the slice
    // yet its structure lands behind `}` as well (task #710).
    let tail_regions = all_regions(text, tokens);
    let split = split_close(tokens, close);
    let tail_tokens = tail::command_tail(&split, &tail_regions, !extension);
    let (redirects, background) = tail::redirects(&tail_tokens, text)?;
    Ok(GroupBlock {
        body,
        redirects,
        background,
    })
}

/// The tokens after the closing brace, with `}` split off the glued form
/// (`}>out3` gives the `>out3` token, aligned with its raw range and quote
/// mask), so a glued redirect parses as the group's redirection. The
/// unglued tail is borrowed; only the glued split allocates, since its
/// first token is new.
fn split_close<'a>(tokens: &'a [Token], close: usize) -> Cow<'a, [Token]> {
    let tail = tokens.get(close + 1..).unwrap_or(&[]);
    let Some(Token {
        word: t,
        start,
        end,
        fully_quoted: fq,
        mask,
        spans,
    }) = tokens.get(close)
    else {
        return Cow::Borrowed(tail);
    };
    let Some(rest) = t.get(1..).filter(|_| !t.eq_bytes(b"}")) else {
        return Cow::Borrowed(tail);
    };
    // A pair glued to the brace (`}\<newline>`, task #819) is no word
    // byte: strip every leading pair from the rest, so `}\<newline>>out`
    // hands the tail the `>out` token and a lone pair hands it nothing.
    let pairs = crate::bytes::continuation::pair_head(rest.as_bytes().unwrap_or(b""));
    let Some(rest) = rest.get(pairs..).filter(|r| !r.is_empty()) else {
        return Cow::Borrowed(tail);
    };
    let mut out = vec![Token {
        word: rest,
        start: start + 1 + pairs,
        end: *end,
        fully_quoted: *fq,
        mask: mask.get(1 + pairs..).unwrap_or(&[]).to_vec(),
        spans: value_spans(spans, pairs),
    }];
    out.extend_from_slice(tail);
    Cow::Owned(out)
}

#[cfg(test)]
mod tests;
