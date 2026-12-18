// mutants: -C --lib -C --test -C subshell -- -E 'test(/^parse::subshell_block::/) | binary(subshell)'

//! The subshell's **tail**: the redirections written after the closing paren —
//! the path family and the `&>` family, taken by the same parsers
//! `parse/group_block/tail.rs` drives (task #316 mirrors it shape for shape) —
//! and the bare `&` behind the closer, the background flag. A pipeline, `&&`,
//! a second bare `&`, the `&>` pidvar half and a trailing plain word stay
//! refusals: the cond layer splits the statement before the parse layer sees
//! an operator, so what reaches this walk is the tail's own business.

use super::Token;
use crate::error::parse::ParseError;
use crate::parse::bg_redirect::parse_bg_redirect;
use crate::parse::block_tail::heredoc;
use crate::parse::classify::parse_redirect;
use crate::parse::here_string::parse_here_string;
use crate::parse::pipe_token_span;
use crate::redirect::RedirectDef;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt, bail};
use sys::ScriptText;

/// The redirections written after `)`, in source order, and the subshell's
/// **background** flag the bare `&` behind the closer sets — the group tail
/// walk's dispatch order (here-doc → here-string → `&>` → path), one rule with
/// its readers. The `&>` family's **pidvar** half (`&>&name`) stays a
/// simple-command position, as at the group: bash rejects it behind a `)`.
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
        // pipe-token predicate): a pipe behind `)` is the pipeline handoff
        // (task #749) — `parse/dispatch.rs` answers it **before** this builder
        // runs, so the refusal stays the builder's own pinned rule for the
        // direct call, at the measured rc.
        if pipe_token_span(line, *start, *end) {
            bail!(ParseError::UnexpectedPipe);
        }
        // The **bare** `&` behind the closer is the subshell's background flag,
        // through the one span predicate the separator family reads
        // ([`Token::span_word`]); a **second** bare `&` bails the invalid-split
        // rule, matching the group's pinned `& &`.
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
        bail!(ParseError::SubshellTrailingWord);
    }
    Ok((redirects, background))
}
