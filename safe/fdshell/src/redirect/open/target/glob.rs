//! The redirect target's glob at its own base, with the no-match policy the
//! argument pipeline shares (task #369): `glob::matches` for the raw list,
//! [`glob::no_match`] on an empty one.

// mutants: -C --lib -C --test -C strict -- -E 'test(/^redirect::open::/) | binary(strict)'

use alloc::vec;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt, bail};
use sys::LocalFd;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::error::redirect::OpenRedirectError;
use crate::glob::{NoMatch, no_match};
use crate::mask::MaskBit;
use crate::state::ShellState;

/// The names one target word contributes: the raw matches at `base` (the
/// strict pin or the process CWD), and on an empty list the shared no-match
/// policy — `failglob` errors with the field's own name, `nullglob` deletes
/// the word, otherwise the literal word (bash parity, measured 2026-12-13).
pub(super) fn names(
    word: &ShortCStr,
    mask: &[MaskBit],
    cell: &ForkCell<ShellState>,
    base: Option<&LocalFd>,
) -> Result<Vec<ShortCStr>, Report<OpenRedirectError>> {
    let matches =
        crate::glob::matches(word, mask, cell, base).change_context(OpenRedirectError::Glob)?;
    if !matches.is_empty() {
        return Ok(matches);
    }
    // `matches` released the cell borrow; re-borrow for the option policy.
    let opts = cell
        .borrow()
        .change_context(OpenRedirectError::Never)?
        .options;
    match no_match(opts) {
        NoMatch::Error => bail!(OpenRedirectError::GlobNoMatch { name: word.clone() }),
        NoMatch::Delete => Ok(Vec::new()),
        NoMatch::Literal => Ok(vec![word.clone()]),
    }
}
