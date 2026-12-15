// mutants: -C --lib -C --test -C read -C --test -C trap -- -E 'test(/^intercept::read::tests::/) | binary(read) | binary(trap)'

use alloc::vec::Vec;
use core::cmp::Ordering;

use crate::error::cmd::CmdError;
use crate::parse::CommandLine;
use crate::state::ShellState;
use crate::substitute::PercentArm;
use crate::substitute::substitute_args_percent;
use error_stack::{Report, ResultExt};
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

mod split;

/// Every word of the command through the argument pipeline, before the handler
/// parses its grammar (task #632 R1). The `%` arm is **off**: `-u %name` is an
/// fd-variable word and keeps its leading `%` for `SourceFd` to strip (R2).
pub(crate) fn expand(
    cmdline: &CommandLine,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<ShortCStr>, Report<CmdError>> {
    substitute_args_percent(
        &cmdline.args,
        &cmdline.args_mask,
        &cmdline.args_span,
        &cmdline.args_quoted,
        PercentArm::Off,
        cell,
    )
    .change_context(CmdError::Resolve)
}

/// The `-p` operand: the **field** at the operand's word index. bash decodes
/// prompt escapes only for its four prompt drawers, so the operand is an ordinary
/// word — the pipeline's field, and when it splits, the first field is the
/// operand and the rest are names.
pub(crate) fn prompt_operand(fields: &[ShortCStr], index: Option<usize>) -> ShortCStr {
    match index.and_then(|i| fields.get(i)) {
        Some(field) => field.clone(),
        None => ShortCStr::default(),
    }
}

pub(crate) fn split_fields(data: &[u8], num_targets: usize, ifs: &[u8]) -> Vec<Vec<u8>> {
    let line = split::trim_edges(data, ifs);
    let ranges = split::field_ranges(line, ifs);
    // Rule 30's site: the decision stands at a macro over `cmp`, because the equality class
    // it shares with `pad`/`head_and_tail` is the census the old registry entry carried.
    if matches!(ranges.len().cmp(&num_targets), Ordering::Less) {
        return split::pad(&ranges, line, num_targets);
    }

    split::head_and_tail(&ranges, line, num_targets)
}
