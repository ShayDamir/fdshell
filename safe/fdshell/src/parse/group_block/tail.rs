// mutants: -C --lib -C --test -C group -- -E 'test(/^parse::group_block::/) | binary(group)'

//! The group's **tail**: the redirections written after the closing brace —
//! the path family and, since task #409, the `&>` family (`{ …; } &> f`,
//! `{ …; }&>>f`), taken by the same parsers the keyword block's tail and the
//! simple-command collector use. Extracted from `parse/group_block.rs` for the
//! line budget (task #354); the
//! closer logic (`split_close`) stays with the closer rule.
//!
//! Since task #187 the tail also takes the two here-family operators, through
//! [`heredoc`] and [`parse_here_string`] — the same arms `parse/block_tail.rs`
//! drives, at the group's granularity: the builder hands this walk the
//! **reconstructed** text (the group's own bytes, `\n`, the regions its operators
//! claimed), so the tail's operator claims its own region of that text's stream.
//!
//! Since task #188 the tail also takes the **bare** `&` behind `}` — the group's
//! background flag (POSIX #3.2), and the one shape the walk accepts and keeps
//! walking. `&&`, the pidvar half and a trailing word stay refusals.

use super::Token;
use crate::error::parse::ParseError;
use crate::parse::bg_redirect::parse_bg_redirect;
use crate::parse::block_tail::heredoc;
use crate::parse::classify::parse_redirect;
use crate::parse::here_string::parse_here_string;
use crate::parse::pipe_token_span;
use crate::redirect::RedirectDef;
use alloc::borrow::Cow;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt, bail};
use sys::ScriptText;

/// Cut the here-doc structure the builder appended **behind** the closing brace
/// out of the tail. In **append** mode the group's own regions travel after `}`
/// (`parse/part_text`, the rule every block arm shares, task #315): a **body**
/// region's words are blanked by the tokenizer (task #266) and a **terminator**
/// line's words are not, so the delimiter word and the newlines around the
/// region stay tokens. The cut is the newline the append inserts **before** the
/// first region that has **bytes**: every token at/after it is heredoc structure,
/// never something the group's own text wrote after `}` (a `} > out` word starts
/// before that newline, so it stays). With no append — no region, an
/// end-of-file claim (task #364, whose region has no bytes and so appended no
/// line), or extension mode, where the regions are interleaved with the group's
/// own lines — the tail is exactly the group's text and nothing is cut, which
/// keeps every pinned tail message byte-ident.
///
/// `regions` is the region list of the **text**, not of the body slice, because
/// the builder is handed the reconstructed text (task #187): the run layer's
/// `cond/part::reconstruct` appends the regions a *tail* operator claimed, and
/// those lines are structure for this cut exactly like the body's own are. The
/// builder's own claim (the body slice's) stays the discriminator above and the
/// `part_text` input — the two lists coincide whenever the body has the operator,
/// and only the tail's is left when it does not. `pub(crate)`: the subshell
/// builder (task #316) rides the same cut with its own closer rule.
pub(crate) fn command_tail<'a>(
    tail: &'a [Token],
    regions: &[(usize, usize)],
    append: bool,
) -> Cow<'a, [Token]> {
    let Some(&(first, _)) = regions.first().filter(|(start, end)| append && end > start) else {
        return Cow::Borrowed(tail);
    };
    // The appended newline is the byte just before the region's first body line.
    let cut = first.saturating_sub(1);
    Cow::Owned(
        tail.iter()
            .filter(|Token { start, .. }| *start < cut)
            .cloned()
            .collect(),
    )
}

/// The redirections written after `}`, in source order, and the group's
/// **background** flag the bare `&` behind the closer sets (task #188) — the walk
/// **keeps judging** the tokens behind it, so no shape is silently dropped. The
/// dispatch order is the one `parse/block_tail.rs` and
/// `parse/command/collect_tail.rs` keep — here-doc → here-string → `&>` → path —
/// so the families stay one rule with four readers, and it is provably
/// non-contending: [`heredoc::def_at`] reads the raw-span shape of a `<<` (its
/// `is_chevron` excludes a `<<<`), [`parse_here_string`] only fires on a `<<<`
/// span, and [`parse_redirect`] declines a `&`-prefixed token. A here-doc or
/// here-string behind the `}` belongs to the whole group (task #187): `text` is the
/// reconstructed text, so the arm claims the region of **its own** operator at the
/// group's granularity. What stays a refusal is a pipeline, `&&`, a **second** bare
/// `&`, a trailing plain word, and the `&>` family's pidvar half (`&>&name`) — the
/// pidvar is a simple-command position.
pub(super) fn redirects(
    tail: &[Token],
    text: &ScriptText,
) -> Result<(Vec<RedirectDef>, bool), Report<ParseError>> {
    let line = text.as_bytes().change_context(ParseError::Never)?;
    let mut redirects = Vec::new();
    let mut background = false;
    let mut i = 0;
    while i < tail.len() {
        let tok = tail.get(i).ok_or(ParseError::Never)?;
        let Token {
            word: t,
            start,
            end,
            ..
        } = tok;
        if let Some((def, extra)) = heredoc::def_at(text, tail, i)? {
            redirects.push(def);
            i += extra + 1;
            continue;
        }
        if let Some((def, extra)) = parse_here_string(line, tail, i)? {
            redirects.push(def);
            i += extra + 1;
            continue;
        }
        // The `&>` family's redirect arms (`&> f`, `&>>f`, the `%var` target) are
        // [`parse_bg_redirect`]'s — the one parser `parse/command/collect_tail.rs`
        // and `parse/block_tail.rs` drive, so the family's dispatch order
        // (here-doc → `&>` → path) is one rule with three readers, and it is
        // provably non-contending: [`parse_redirect`] declines a `&`-prefixed
        // token. The family's **pidvar** half (`&>&name`, `&>|&name`) stays a
        // simple-command position: bash rejects it behind a `}` (rc 2), so it keeps
        // this file's message for every `&` shape.
        if let Some((bg, extra)) = parse_bg_redirect(tail, i)? {
            if bg.pidvar.is_some() {
                bail!(ParseError::UnexpectedChar { ch: b'&' });
            }
            redirects.extend(bg.redirects);
            i += extra + 1;
            continue;
        }
        if let Some((def, extra)) = parse_redirect(tail, i)? {
            redirects.push(def);
            i += extra + 1;
            continue;
        }
        // The whole-word `|` test is [`pipe_token_span`]'s (task #261's ONE
        // pipe-token predicate, migrated here by #346): only a span of exactly
        // one `|` byte is the tokenizer's pipe token, so a quoted `"|"` / `'|'`
        // and an escaped `\|` fall through to the trailing-word row task #336
        // pinned.
        if pipe_token_span(line, *start, *end) {
            bail!(ParseError::UnexpectedPipe);
        }
        // The **bare** `&` behind the closer is the group's background flag (POSIX
        // #3.2, task #188), through the one span predicate the separator family
        // reads ([`Token::span_word`]): a quoted `"&"` / `'&'` and an escaped `\&`
        // keep their quote byte or backslash, so the gate declines them and the
        // prefix refusal below answers. A **second** bare `&` bails the
        // invalid-split rule, matching the body's pinned `& &` (LESSONS: "A
        // separator-shaped word needs the span gate").
        if tok.span_word(b"&") {
            if background {
                bail!(ParseError::UnexpectedChar { ch: b'&' });
            }
            background = true;
            i += 1;
            continue;
        }
        if t.starts_with(b"&") {
            bail!(ParseError::UnexpectedChar { ch: b'&' });
        }
        bail!(ParseError::GroupTrailingWord);
    }
    Ok((redirects, background))
}

#[cfg(test)]
mod tests;
