// mutants: -C --lib -C --test -C colon -C --test -C unset_expand -C --test -C positional -C --test -C arith -C --test -C quotes -- -E 'test(/^substitute::/) | binary(colon) | binary(unset_expand) | binary(positional) | binary(arith) | binary(quotes)'
//! The word-list pipeline itself: [`super::words`] holds the entry points that
//! pick the `%` arm's policy, this module runs it (task #632).

use alloc::vec::Vec;
use error_stack::Report;
use hashbrown::HashMap;
use sys::ExportedFd;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::error::resolve::ResolveError;
use crate::mask::MaskBit;
use crate::state::ShellState;

use super::fields::word_fields;
use super::surface::PercentArm;

/// The argument pipeline, one word at a time: [`word_fields`] expands the word
/// and splits it on IFS, and every field is pathname-expanded **here** —
/// CWD-rooted, with the `nullglob`/`failglob` policy (`glob::expand`). The one
/// fd `cache` is shared by every word of the call, as the `%fd` lookups repeat.
pub(crate) fn run(
    args: &[ShortCStr],
    args_mask: &[Vec<MaskBit>],
    args_span: &[Vec<usize>],
    args_quoted: &[bool],
    percent: PercentArm,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<ShortCStr>, Report<ResolveError>> {
    let mut result = Vec::new();
    let mut cache: HashMap<ShortCStr, ExportedFd> = HashMap::new();
    for (i, arg) in args.iter().enumerate() {
        let mask = args_mask.get(i).map(Vec::as_slice).unwrap_or(&[]);
        let spans = args_span.get(i).map(Vec::as_slice).unwrap_or(&[]);
        let quoted = args_quoted.get(i).copied().unwrap_or(false);
        for (word, word_mask) in word_fields(arg, mask, spans, quoted, percent, &mut cache, cell)? {
            push_word(&mut result, &word, &word_mask, cell)?;
        }
    }
    Ok(result)
}

/// One word through the same pipeline [`run`] drives per argument: expand,
/// IFS-split, glob — borrowing its mask and spans, so a single-word caller
/// (word 0, `command_word::fields`) pays no owned-`Vec` round-trip.
pub(crate) fn run_one(
    word: &ShortCStr,
    mask: &[MaskBit],
    spans: &[usize],
    quoted: bool,
    percent: PercentArm,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<ShortCStr>, Report<ResolveError>> {
    let mut result = Vec::new();
    let mut cache: HashMap<ShortCStr, ExportedFd> = HashMap::new();
    for (field, field_mask) in word_fields(word, mask, spans, quoted, percent, &mut cache, cell)? {
        push_word(&mut result, &field, &field_mask, cell)?;
    }
    Ok(result)
}

/// One word after IFS splitting: a fully quoted word is kept as-is (even
/// empty), any other word is pathname-expanded first.
fn push_word(
    result: &mut Vec<ShortCStr>,
    word: &ShortCStr,
    mask: &[MaskBit],
    cell: &ForkCell<ShellState>,
) -> Result<(), Report<ResolveError>> {
    if super::surface::fully_quoted(mask) {
        result.push(word.clone());
        return Ok(());
    }
    for expanded in crate::glob::expand(word, mask, cell)? {
        result.push(expanded);
    }
    Ok(())
}
