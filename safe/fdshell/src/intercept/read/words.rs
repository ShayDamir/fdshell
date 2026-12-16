// mutants: -C --lib -C --test -C read -C --test -C trap -- -E 'test(/^intercept::read::tests::/) | binary(read) | binary(trap)'

use alloc::vec::Vec;
use core::cmp::Ordering;

use crate::error::cmd::CmdError;
use crate::parse::CommandLine;
use crate::state::ShellState;
use crate::substitute::PercentArm;
use error_stack::Report;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use super::flags::Prompt;

mod split;

/// Every word of the command through the argument pipeline, before the handler
/// parses its grammar (task #632 R1). The `%` arm is **off**: `-u %name` is an
/// fd-variable word and keeps its leading `%` for `SourceFd` to strip (R2).
pub(crate) fn expand(
    cmdline: &CommandLine,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<ShortCStr>, Report<CmdError>> {
    crate::intercept::expanded_words(cmdline, PercentArm::Off, cell)
}

/// The `-p` prompt's bytes. A spaced operand is the **field** at the operand's
/// word index — bash decodes prompt escapes only for its four prompt drawers, so
/// the operand is an ordinary word, the pipeline's field, and when it splits the
/// first field is the prompt and the rest are names. A glued operand (`-pWORD`)
/// is the raw bytes the word already carries.
pub(crate) fn prompt_text<'a>(
    fields: &'a [ShortCStr],
    prompt: Option<&Prompt<'a>>,
) -> Option<&'a [u8]> {
    match prompt {
        Some(Prompt::Word(index)) => fields.get(*index).and_then(|field| field.as_bytes().ok()),
        Some(Prompt::Glued(bytes)) => Some(bytes),
        None => None,
    }
}

/// Every field of the line, in order — no pad and no head-and-tail, because
/// bash's `-a` splits the whole line (`list_string`) into the array's elements.
pub(crate) fn all_fields(data: &[u8], ifs: &[u8]) -> Vec<Vec<u8>> {
    let line = split::trim_edges(data, ifs);
    split::field_ranges(line, ifs)
        .iter()
        .filter_map(|&(start, end)| line.get(start..end))
        .map(|field| field.to_vec())
        .collect()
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
