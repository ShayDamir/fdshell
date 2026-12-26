// mutants: -C --lib -C --test -C glob -- -E 'test(/^glob::/) | binary(glob)'

//! Glob (pathname) expansion: a pattern word becomes its sorted matches.
//!
//! A word expands when it holds an unquoted, unescaped `*`, `?`, or valid
//! bracket expression. `matches` returns the raw match list; the no-match
//! policy is [`no_match`] — one owner of the option ordering, shared by name
//! by `expand` (CWD-rooted) and the redirect target's own base.

mod r#match;
mod walk;

pub(crate) use r#match::bracket::class::{class_contains, class_end, class_known, is_class_start};
pub(crate) use r#match::completions::{completions, earliest_tail, tails};
pub(crate) use r#match::has_unquoted_pattern;
pub(crate) use r#match::match_component;
pub(crate) use r#match::token::literal;

use alloc::vec;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use sys::LocalFd;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::error::resolve::ResolveError;
use crate::mask::MaskBit;
use crate::options;
use crate::state::ShellState;

/// Raw pathname matches of `word` (with its quote `mask`), bytewise-sorted.
///
/// A word with no unquoted pattern bytes — and the empty word — yields
/// `[word]` without touching the filesystem; a pattern with no matches yields
/// `[]`. `dotglob` is read from `cell` (block-scoped borrow) and threaded
/// into the walk, which roots a relative pattern at `base` (the strict-mode
/// resolution base — the user's pin or the pinned `%CWD` fd) or at the process
/// CWD when `base` is `None`.
pub(crate) fn matches(
    word: &ShortCStr,
    mask: &[MaskBit],
    cell: &ForkCell<ShellState>,
    base: Option<&LocalFd>,
) -> Result<Vec<ShortCStr>, Report<ResolveError>> {
    let bytes = word.as_bytes().change_context(ResolveError::Never)?;
    if !r#match::has_unquoted_pattern(bytes, mask) {
        return Ok(vec![word.clone()]);
    }
    let (dotglob, noglob) = {
        let state = cell.borrow().change_context(ResolveError::RefNotFound)?;
        (
            state.option_on(options::DOTGLOB),
            state.option_on(options::NOGLOB),
        )
    };
    if noglob {
        // `set -f`: the pattern word passes through verbatim (no filesystem).
        return Ok(vec![word.clone()]);
    }
    Ok(walk::walk(word, mask, dotglob, base)
        .into_iter()
        .filter_map(|n| ShortCStr::from_vec(n).ok())
        .collect())
}

/// What a pattern with no matches means under the shell options: the policy
/// both glob surfaces share (the argument pipeline via [`expand`], a redirect
/// target via its own base — each renders the error in its own domain).
pub(crate) enum NoMatch {
    /// `failglob`: the no-match pattern is an error.
    Error,
    /// `nullglob`: the no-match pattern is deleted (zero words).
    Delete,
    /// Neither option: the pattern passes through as one word.
    Literal,
}

/// The no-match policy on the option bits, `failglob` checked before
/// `nullglob` (bash's ordering: both set, `failglob` wins).
pub(crate) fn no_match(opts: u32) -> NoMatch {
    if opts & options::FAILGLOB != 0 {
        NoMatch::Error
    } else if opts & options::NULLGLOB != 0 {
        NoMatch::Delete
    } else {
        NoMatch::Literal
    }
}

/// Glob-expand `word` into result words, applying [`no_match`] on a pattern
/// with no matches. A non-pattern word is one word (its own clone); matches
/// are bytewise-sorted full paths (callers assign any trace origin).
pub(crate) fn expand(
    word: &ShortCStr,
    mask: &[MaskBit],
    cell: &ForkCell<ShellState>,
) -> Result<Vec<ShortCStr>, Report<ResolveError>> {
    // Word/command-name expansion stays CWD-rooted (bash semantics): the
    // strict bans guard the root escapes (redirect targets, program paths).
    let names = matches(word, mask, cell, None)?;
    if !names.is_empty() {
        return Ok(names);
    }
    // `matches` released the cell borrow; re-borrow for the option policy.
    let opts = cell
        .borrow()
        .change_context(ResolveError::RefNotFound)?
        .options;
    match no_match(opts) {
        NoMatch::Error => Err(Report::new(ResolveError::GlobNoMatch {
            word: word.clone(),
        })),
        NoMatch::Delete => Ok(Vec::new()),
        NoMatch::Literal => Ok(vec![word.clone()]),
    }
}

#[cfg(test)]
mod tests;
