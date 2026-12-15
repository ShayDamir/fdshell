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

use super::surface::{EscapeArm, PercentArm, TildeArm};

/// The argument pipeline's entry with the `%` arm **firing** (task #371): every
/// surface but the redirect target and the fd-variable families
/// (`substitute_args_percent`, task #632). The pipeline itself is
/// [`super::pipeline::run`].
pub fn substitute_args(
    args: &[ShortCStr],
    args_mask: &[Vec<MaskBit>],
    args_span: &[Vec<usize>],
    args_quoted: &[bool],
    cell: &ForkCell<ShellState>,
) -> Result<Vec<ShortCStr>, Report<ResolveError>> {
    super::pipeline::run(
        args,
        args_mask,
        args_span,
        args_quoted,
        PercentArm::Fires,
        cell,
    )
}

/// The same pipeline with the `%` arm's policy the caller's surface owns: a
/// family that reads an fd-variable word keeps `%name` verbatim, so `shopt
/// --dirfd %name` and `read -u %name` still see the `%` their own grammar strips
/// (task #632 R2). Everything else is [`substitute_args`].
pub fn substitute_args_percent(
    args: &[ShortCStr],
    args_mask: &[Vec<MaskBit>],
    args_span: &[Vec<usize>],
    args_quoted: &[bool],
    percent: PercentArm,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<ShortCStr>, Report<ResolveError>> {
    super::pipeline::run(args, args_mask, args_span, args_quoted, percent, cell)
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
