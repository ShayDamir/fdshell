//! Word-level substitution: per-argument expansion, IFS splitting, globbing.

// mutants: -C --lib -C --test -C colon -C --test -C unset_expand -C --test -C positional -C --test -C arith -C --test -C quotes -- -E 'test(/^substitute::/) | binary(colon) | binary(unset_expand) | binary(positional) | binary(arith) | binary(quotes)'

use alloc::vec::Vec;
use error_stack::Report;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::error::resolve::ResolveError;
use crate::mask::MaskBit;
use crate::state::ShellState;

use super::surface::PercentArm;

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

/// One word through the pipeline with the `%` arm **firing**, borrowing its
/// mask and spans instead of the quartet [`substitute_args`] reads: the
/// single-word caller that has already picked the word out of a `CommandLine`.
pub fn substitute_one(
    word: &ShortCStr,
    mask: &[MaskBit],
    spans: &[usize],
    quoted: bool,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<ShortCStr>, Report<ResolveError>> {
    super::pipeline::run_one(word, mask, spans, quoted, PercentArm::Fires, cell)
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
