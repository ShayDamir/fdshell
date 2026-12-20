// mutants: -C --lib -- -E 'test(/^bracket::/) | test(/^tests::bracket::/)'

//! The `=~` primary (task #756): the LHS is a word, the RHS rides the same
//! `case` pattern surface `==`/`!=` use — PATTERN expansion, the empty-`IFS`
//! boundary cut, take-first, mask intact — and the two meet in
//! [`crate::regex::match_ere`], which answers the whole match and every capture
//! group's span.
//!
//! The spans are written to `BASH_REMATCH` through the `read -a` door
//! ([`ShellState::set_str_array`]), so the array's scoping, `${…[@]}` reads and
//! `${#…[@]}` count come from the store that already owns them. No match clears
//! it (bash measures `declare -a BASH_REMATCH=()`), and the cell is borrowed
//! only for the leaf write — the two expansions above have already released it
//! (LESSONS: "Never hold a ForkCell borrow across a recursive call that
//! re-borrows").

use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use hashbrown::HashMap;

use crate::bracket::lex::Item;
use crate::error::cmd::CmdError;
use crate::regex::{self, Hit};
use crate::state::ShellState;
use crate::state::readonly;
use sys::ExportedFd;
use sys::ImportedStr;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use super::expand::pattern as pattern_word;
use super::operand;

/// The name the match's spans are written to. Unset at startup, as bash leaves
/// it (`declare -p BASH_REMATCH` → not found, measured): no seed, the first
/// match creates it.
const REMATCH: &core::ffi::CStr = c"BASH_REMATCH";

/// `LHS =~ RHS`: the hit's boolean. The array write is the side effect the
/// caller does not see, and a refused write answers the match's own status —
/// bash keeps the match true when `BASH_REMATCH` is readonly (measured).
pub(super) fn regex(
    items: &[Item],
    lhs: usize,
    rhs: usize,
    cache: &mut HashMap<ShortCStr, ExportedFd>,
    cell: &ForkCell<ShellState>,
) -> Result<bool, Report<CmdError>> {
    let (pat, mask) = pattern_word(
        items.get(rhs).ok_or(Report::new(CmdError::Never))?,
        cache,
        cell,
    )
    .change_context(CmdError::Resolve)?;
    let word = operand(items, lhs, cache, cell)?;
    let text = word.value.as_ref().to_bytes();
    let hit = regex::match_ere(pat.as_bytes().change_context(CmdError::Never)?, &mask, text)?;
    store(hit, text, cell)
}

/// The array write: the hit's spans on a match, an empty element list without
/// one — `set_str_array` clears the store before inserting, which is bash's
/// clear-on-no-match.
fn store(
    hit: Option<Hit>,
    text: &[u8],
    cell: &ForkCell<ShellState>,
) -> Result<bool, Report<CmdError>> {
    let matched = hit.is_some();
    let elements = match hit {
        Some(hit) => spans(hit, text)?,
        None => Vec::new(),
    };
    let name = ShortCStr::from(REMATCH);
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    // The one refusal `set_str_array` has is the readonly attribute, so its
    // `false` **is** the violation line's trigger — the `assign_array` shape.
    if !state.set_str_array(&name, elements) {
        readonly::report(&state, &name);
    }
    Ok(matched)
}

/// One element per span: the whole match first, then the groups in their
/// numbering. A group that did not participate is the empty string.
fn spans(hit: Hit, text: &[u8]) -> Result<Vec<ImportedStr>, Report<CmdError>> {
    hit.into_iter()
        .map(|span| {
            let bytes = span.map_or_else(Vec::new, |(from, to)| {
                text.get(from..to)
                    .map_or_else(Vec::new, |slice| slice.to_vec())
            });
            Ok(ImportedStr::shell(
                ShortCStr::from_vec(bytes).change_context(CmdError::Never)?,
            ))
        })
        .collect()
}
