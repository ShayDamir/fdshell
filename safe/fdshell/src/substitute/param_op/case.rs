//! The case-modification arm (`^` `^^` `,` `,,` `~` `~~`, bash 4.0): flips the
//! value's **bytes**' ASCII case — upper, lower, or toggle — the single spelling
//! on one byte, the doubled one on every byte, and every non-letter byte passes
//! through (bytes, not characters, the substring arm's precedent, README:1668).
//! The optional bash 5.2 pattern argument matches each candidate byte with the
//! pattern family's matcher (`pattern.rs::pattern_word` supplies the word and
//! its output mask); an omitted or empty pattern is `?`, which matches every
//! byte, so the patternless spelling is the pattern form with pattern `?` — one
//! code path. The name goes through the shared nounset-checked lookup, so
//! positionals work by name and an unset name pushes nothing (the substring
//! arm's shape). Pinned in `tests/case_modify.rs` and `case/tests.rs`.

// mutants: -C --lib -C --test -C case_modify -C --test -C pattern -- -E 'test(/^substitute::/) | binary(case_modify) | binary(pattern)'

use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::error::resolve::ResolveError;
use crate::glob::match_component;
use crate::mask::MaskBit;
use crate::state::ShellState;
use crate::substitute::borrow_state;

use super::CaseKind;
use super::pattern::pattern_word;
use super::word::Word;

/// Applies the case arm: flip the value's bytes per the kind, matching each
/// candidate byte against the pattern word when one is given. An unset name
/// pushes nothing; `set -u` bails inside `param_value`. The word is expanded
/// **before** the state is borrowed — a `$()` in it forks a child, which cannot
/// borrow a state the parent already holds (LESSONS).
pub(super) fn apply(
    name: &ShortCStr,
    kind: CaseKind,
    word: &Word,
    cell: &ForkCell<ShellState>,
    out: &mut ShortCStr,
) -> Result<(), Report<ResolveError>> {
    let (pat, pat_mask) = pattern_word(word)?;
    let pat = pat.as_bytes().change_context(ResolveError::Never)?;
    let state = borrow_state(cell)?;
    let Some(value) = state.param_value(name)? else {
        return Ok(());
    };
    let bytes = value.as_bytes().change_context(ResolveError::Never)?;
    let mut flipped = Vec::with_capacity(bytes.len());
    for (i, &b) in bytes.iter().enumerate() {
        let candidate = kind.double() || i == 0;
        if candidate && matches(pat, &pat_mask, b) {
            flipped.push(flip(kind, b));
        } else {
            flipped.push(b);
        }
    }
    out.push(&ShortCStr::from_vec(flipped).change_context(ResolveError::Never)?);
    Ok(())
}

/// Flip one byte's ASCII case per the kind: upper and lower map the letter,
/// toggle swaps it, and every non-letter byte passes through unchanged — bytes,
/// not characters, the substring arm's accepted precedent (README:1668).
fn flip(kind: CaseKind, b: u8) -> u8 {
    match kind {
        CaseKind::Upper(_) => b.to_ascii_uppercase(),
        CaseKind::Lower(_) => b.to_ascii_lowercase(),
        CaseKind::Toggle(_) if b.is_ascii_uppercase() => b.to_ascii_lowercase(),
        CaseKind::Toggle(_) => b.to_ascii_uppercase(),
    }
}

/// Whether one candidate byte is case-converted: an omitted or empty pattern is
/// `?`, which matches every byte, so the patternless spelling flips too. A
/// present pattern is matched byte-by-byte with the pattern family's matcher.
fn matches(pat: &[u8], pat_mask: &[MaskBit], b: u8) -> bool {
    if pat.is_empty() {
        return true;
    }
    match_component(pat, pat_mask, &[b], true)
}

#[cfg(test)]
mod tests;
