// mutants: -C --lib -C --test -C arith -C --test -C set_opts -- -E 'test(/^arith::/) | binary(arith) | binary(set_opts)'
//! The unbraced positional and special parameters of a `$((…))` body:
//! `$0`..`$9`, `$*`, `$@`, `$#`, `$?`, `$-`.
//!
//! bash expands the arithmetic body as text and parses the result, so each form
//! is spliced here as the tokenizer's own two-byte word through the word path's
//! non-split entry — the same move [`super::expand_brace`] makes for `${…}`,
//! which is why `${1}`/`${#}`/`${?}` and the unbraced spellings share one
//! answer. The word is the trigger byte and nothing after it, so a body's `$10`
//! splices `$1` and leaves the `0` to the lexer — `$1` plus a literal `0`, bash's
//! row, never positional 10. Since task #762 the word path's digit arm collects
//! **one** digit on its own, so both surfaces state the same rule.

use alloc::vec;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use hashbrown::HashMap;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::error::resolve::ResolveError;
use crate::mask::MaskBit;
use crate::state::ShellState;
use crate::substitute::substitute_arg;

/// Splice the `$` + trigger word whose `$` sits at `dollar_at` into `out`,
/// returning the index just past it, or `None` when that byte is not a trigger:
/// the walker then copies the `$` verbatim, so `$)`, `$ x` and a trailing `$`
/// keep the lexer's syntax error. `$$`, `$!` and `$name` keep [`super::lex_name`]'s
/// Toks, `$(` and `${` the earlier `expand` arms — the trigger set must not grow
/// into them.
pub(crate) fn splice_special(
    body: &[u8],
    dollar_at: usize,
    cell: &ForkCell<ShellState>,
    out: &mut Vec<u8>,
) -> Result<Option<usize>, Report<ResolveError>> {
    let Some(&trigger) = body.get(dollar_at + 1) else {
        return Ok(None);
    };
    if !is_trigger(trigger) {
        return Ok(None);
    }
    let word = special_word(trigger)?;
    // The mask travels with the word (LESSONS), all-unquoted: the body bytes
    // stood unquoted, the reasoning `expand_brace` states for a region. Spans
    // are input-side only and inert on a `$`-initial word.
    let mask = vec![MaskBit::Unquoted; word.len()];
    let (value, _) = substitute_arg(&word, &mask, &[], &mut HashMap::new(), cell)?;
    out.extend_from_slice(value.as_bytes().change_context(ResolveError::Never)?);
    Ok(Some(dollar_at + 2))
}

/// A positional digit or a single-byte special parameter — the spellings this
/// module owns. `$$`, `$!`, a name, `(` and `{` are absent by design.
fn is_trigger(byte: u8) -> bool {
    matches!(byte, b'0'..=b'9' | b'*' | b'@' | b'?' | b'#' | b'-')
}

/// The two-byte reference word `$` + trigger. Neither byte is a NUL, so the
/// pushes cannot fail (STYLE §4.10).
fn special_word(trigger: u8) -> Result<ShortCStr, Report<ResolveError>> {
    let mut word = ShortCStr::new();
    word.push_byte(b'$').change_context(ResolveError::Never)?;
    word.push_byte(trigger)
        .change_context(ResolveError::Never)?;
    Ok(word)
}
