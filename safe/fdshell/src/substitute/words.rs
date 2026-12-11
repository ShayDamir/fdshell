//! Word-level substitution: per-argument expansion, IFS splitting, globbing.

// mutants: -C --lib -C --test -C colon -C --test -C unset_expand -C --test -C positional -C --test -C arith -C --test -C quotes -- -E 'test(/^substitute::/) | binary(colon) | binary(unset_expand) | binary(positional) | binary(arith) | binary(quotes)'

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
use super::surface::{EscapeArm, PercentArm, TildeArm};

/// The argument pipeline, one word at a time: [`word_fields`] expands the word
/// and splits it on IFS, and every field is pathname-expanded **here** —
/// CWD-rooted, with the `nullglob`/`failglob` policy (`glob::expand`). The one
/// fd `cache` is shared by every word of the call, as the `%fd` lookups repeat.
pub fn substitute_args(
    args: &[ShortCStr],
    args_mask: &[Vec<MaskBit>],
    args_span: &[Vec<usize>],
    args_quoted: &[bool],
    cell: &ForkCell<ShellState>,
) -> Result<Vec<ShortCStr>, Report<ResolveError>> {
    let mut result = Vec::new();
    let mut cache: HashMap<ShortCStr, ExportedFd> = HashMap::new();
    for (i, arg) in args.iter().enumerate() {
        let mask = args_mask.get(i).cloned().unwrap_or_default();
        let spans = args_span.get(i).cloned().unwrap_or_default();
        let quoted = args_quoted.get(i).copied().unwrap_or(false);
        for (word, word_mask) in word_fields(
            arg,
            &mask,
            &spans,
            quoted,
            PercentArm::Fires,
            &mut cache,
            cell,
        )? {
            push_word(&mut result, &word, &word_mask, cell)?;
        }
    }
    Ok(result)
}

/// One argument of a non-splitting **word-list** consumer (`let`, task
/// #288): the `Join::Text` text, then the **boundary-only cut** — the empty
/// `IFS` splits no byte, so only the `$@` arm's recorded boundaries close a
/// field (the `substitute/pattern.rs` precedent, minus the take-first). No
/// globbing: `let` does not glob. An expansion that cuts to nothing yields
/// the empty text as its one piece, so `let "$@"` with no positionals reaches
/// the evaluator as bash's `expression expected` does.
pub(crate) fn substitute_text_word(
    arg: &ShortCStr,
    mask: &[MaskBit],
    spans: &[usize],
    cache: &mut HashMap<ShortCStr, ExportedFd>,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<ShortCStr>, Report<ResolveError>> {
    let (text, text_mask, origin) = super::arg::substitute_arg_marked(
        arg,
        mask,
        spans,
        super::Join::Text,
        PercentArm::Fires,
        TildeArm::Fires,
        EscapeArm::Folds,
        cache,
        cell,
    )?;
    let mut pieces: Vec<ShortCStr> =
        super::split::split_word(&text, &text_mask, &ShortCStr::new(), &origin)?
            .into_iter()
            .map(|(piece, _)| piece)
            .collect();
    if pieces.is_empty() {
        pieces.push(text);
    }
    Ok(pieces)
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
