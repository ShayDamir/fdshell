//! The pattern operator family (`#`, `##`, `%`, `%%`): anchored removal of the
//! shortest/longest prefix (or suffix) of the parameter's value that matches the
//! word pattern. A word pattern is `*`, `?`, `[...]`, `\X`, and quoted bytes;
//! a word that carries an expansion trigger runs the ordinary word pipeline
//! first, and the matcher sees the **pipeline's output mask** (task #174):
//! the `$`-arms fire, the word's own quote bits make the expansion's result
//! literal (`p='a*'; ${v#"$p"}` does not strip, `${v#$p}` does), the pattern
//! grammar consumes escape pairs itself so the pipeline keeps them, and the
//! `~`/`%` arms are off on this surface. A word with no trigger byte takes the
//! no-trigger identity path, as every word surface does, so its own mask slice
//! is what the matcher reads. There is no `FNM_PERIOD` dot rule, and `set -f`
//! (noglob) does not affect the match.

// mutants: -C --lib -C --test -C pattern -C --test -C quotes -- -E 'test(/^substitute::/) | binary(pattern) | binary(quotes)'

use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::error::resolve::ResolveError;
use crate::glob::{completions, literal, tails};
use crate::mask::MaskBit;
use crate::mask::quoted_at;
use crate::state::ShellState;
use crate::substitute::borrow_state;
use crate::substitute::surface::{PercentArm, has_trigger};

use super::ParamOp;
use super::word::Word;

/// Applies a pattern operator. No match leaves the value whole (rc 0); an unset
/// parameter pushes nothing, and `set -u` bails inside `param_value`.
pub(super) fn apply(
    name: &ShortCStr,
    op: ParamOp,
    word: &Word,
    cell: &ForkCell<ShellState>,
    out: &mut ShortCStr,
) -> Result<(), Report<ResolveError>> {
    // Expand **before** borrowing the state: a `$()` in the word forks a child,
    // and the child cannot borrow a state the parent already holds.
    let (pat, pat_mask) = pattern_word(word)?;
    let state = borrow_state(cell)?;
    if let Some(value) = state.param_value(name)? {
        let k = strip_len(
            value.as_bytes().change_context(ResolveError::Never)?,
            pat.as_bytes().change_context(ResolveError::Never)?,
            &pat_mask,
            op.longest(),
            op.prefix(),
        );
        let rest = if op.prefix() {
            value.get(k..)
        } else {
            value.get(..value.len() - k)
        };
        out.push(rest.ok_or(ResolveError::Never)?);
    }
    Ok(())
}

/// The pattern text and mask the matcher gets: a word with a trigger byte runs
/// the pipeline with this surface's policy (set on the `Word` at
/// `apply_param_op`) and matches with the pipeline's output mask; a word
/// without one is the identity, and [`pattern_mask`] rebuilds its mask slice.
/// The case family's pattern argument is a pattern word too, so it reads this.
pub(super) fn pattern_word(word: &Word) -> Result<(ShortCStr, Vec<MaskBit>), Report<ResolveError>> {
    let bytes = word
        .literal
        .as_bytes()
        .change_context(ResolveError::Never)?;
    if !has_trigger(bytes, PercentArm::Off) {
        return Ok((
            word.literal.clone(),
            pattern_mask(word.mask, word.start, bytes.len()),
        ));
    }
    let expanded = word.expand()?;
    Ok((expanded.text, expanded.mask))
}

/// The pattern bytes' quote mask: the word-mask slice starting at `start` (the
/// word index of the first pattern byte), padded with `false` when the mask is
/// shorter than the pattern. The tokenizer strips `"` bytes from the word text,
/// so a quoted pattern byte is a masked byte, never a `"` byte.
fn pattern_mask(mask: &[MaskBit], start: usize, len: usize) -> Vec<MaskBit> {
    let mut out = Vec::new();
    for i in 0..len {
        out.push(MaskBit::from_quoted(quoted_at(mask, start + i)));
    }
    out
}

/// Length of the anchored prefix (`prefix`) or suffix of `value` that matches
/// `pat` in full, `0` when nothing matches (so nothing is stripped). A
/// pattern with no unquoted pattern byte is one `starts_with`/`ends_with`
/// against its decoded literal bytes; a wildcard pattern is one completion
/// DP, and shortest/longest is the first/last hit in its row.
fn strip_len(value: &[u8], pat: &[u8], pat_mask: &[MaskBit], longest: bool, prefix: bool) -> usize {
    if let Some(lit) = literal(pat, pat_mask) {
        let hit = if prefix {
            value.starts_with(&lit)
        } else {
            value.ends_with(&lit)
        };
        return if hit { lit.len() } else { 0 };
    }
    if prefix {
        let done = completions(pat, pat_mask, value);
        if longest {
            done.iter().rposition(|&hit| hit).unwrap_or(0)
        } else {
            done.iter().position(|&hit| hit).unwrap_or(0)
        }
    } else {
        // `tails[s]` says `pat` matches `value[s..]`: the strip length is
        // `value.len() - s`, so longest is the first hit, shortest the last.
        let done = tails(pat, pat_mask, value);
        let s = if longest {
            done.iter().position(|&hit| hit)
        } else {
            done.iter().rposition(|&hit| hit)
        };
        s.map_or(0, |s| value.len() - s)
    }
}
