// mutants: -C --lib -C --test -C envvars -C --test -C declare -- -E 'binary(envvars) | binary(declare)'

//! The **word pass** of the `export`/`declare` surfaces (task #732 split, to keep
//! [`super`] under the 90-LoC cap): one word per operand — the expanded name and
//! the expanded value, each with the quoting it was written with.

use alloc::vec::Vec;

use error_stack::{Report, ResultExt};
use hashbrown::HashMap;

use crate::error::cmd::CmdError;
use crate::mask::MaskBit;
use crate::parse::{CommandLine, name_mask, name_spans, value_mask, value_spans};
use crate::state::ShellState;
use sys::fork_cell::ForkCell;
use sys::{ExportedFd, ImportedStr, ScriptText, ShortCStr, Trace};

/// The operands from `from` on, expanded: the word's mask comes from `args_mask`
/// by index (never `zip`), the name takes the mask's prefix and the value the
/// mask and spans **sliced at the `=`** — the one place that offset exists
/// (`parse/envassign/value.rs`), and both halves are expanded with the quoting
/// they were written with (task #632 R3). `from` is the `declare` family's
/// `operands_from`: its option words are consumed before the operand list
/// starts, while the index into the masks and spans stays absolute.
pub(crate) fn expand_from(
    cmdline: &CommandLine,
    from: usize,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<(ShortCStr, Option<ImportedStr>)>, Report<CmdError>> {
    let mut cache: HashMap<ShortCStr, ExportedFd> = HashMap::new();
    let mut words = Vec::new();
    let (masks, spans_at) = (cmdline.args_mask.as_slice(), cmdline.args_span.as_slice());
    for (i, word) in cmdline.args.iter().enumerate().skip(from) {
        let split = word.split_once_byte(b'=').map(|(n, v)| (n, Some(v)));
        let (name, raw) = split.unwrap_or_else(|| (word.clone(), None));
        let word_mask: &[MaskBit] = masks.get(i).map(Vec::as_slice).unwrap_or(&[]);
        let word_spans: &[usize] = spans_at.get(i).map(Vec::as_slice).unwrap_or(&[]);
        let expanded = expand_name(
            &name,
            name_mask(word_mask, name.len()),
            name_spans(word_spans, name.len()).as_slice(),
            &mut cache,
            cell,
        )?;
        let mask = value_mask(word_mask, name.len());
        let spans = value_spans(word_spans, name.len());
        words.push((
            expanded,
            expand_value(raw, &mask, &spans, text, &mut cache, cell)?,
        ));
    }
    Ok(words)
}

/// The `NAME` part: the bare-assignment path (`substitute_arg`) on the word's own
/// mask prefix — no IFS splitting, no globbing, the quoting it was written with
/// (task #632 R3; `local`'s value rule, extended to the name).
fn expand_name(
    name: &ShortCStr,
    mask: &[MaskBit],
    spans: &[usize],
    cache: &mut HashMap<ShortCStr, ExportedFd>,
    cell: &ForkCell<ShellState>,
) -> Result<ShortCStr, Report<CmdError>> {
    let (expanded, _) = crate::substitute::substitute_arg(name, mask, spans, cache, cell)
        .change_context(CmdError::Resolve)?;
    Ok(expanded)
}

/// The `=value` part, expanded with no re-splitting and no globbing and traced
/// by [`crate::run_origin::assign_origin`] exactly like a plain assignment
/// (`run_dispatch/assign_str.rs`), so `explain` reports the value's own source.
fn expand_value(
    raw: Option<ShortCStr>,
    mask: &[MaskBit],
    spans: &[usize],
    text: &ScriptText,
    cache: &mut HashMap<ShortCStr, ExportedFd>,
    cell: &ForkCell<ShellState>,
) -> Result<Option<ImportedStr>, Report<CmdError>> {
    let Some(value) = raw else {
        return Ok(None);
    };
    let (expanded, _) = crate::substitute::substitute_arg(&value, mask, spans, cache, cell)
        .change_context(CmdError::Resolve)?;
    let origin = crate::run_origin::assign_origin(&value, text.origin.clone(), cell)?;
    Ok(Some(ImportedStr::new(
        expanded,
        Trace::at(text.start, origin),
    )))
}
