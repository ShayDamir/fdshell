// mutants: -C --lib -C --test -C envvars -C --test -C declare -- -E 'binary(envvars) | binary(declare)'

//! The **word pass** of the `export`/`declare` surfaces (task #732 split, to keep
//! [`super`] under the 90-LoC cap): the two halves one operand word is expanded
//! with — the expanded name and the expanded value, each with the quoting it was
//! written with.
//!
//! The operand **list** those halves build is [`crate::array_operand::walk`]'s
//! (task #800): it claims a `NAME=(…)` region as one operand and calls these two
//! for every plain word, so the halves stay the surfaces' and the claim stays the
//! walk's.

use error_stack::{Report, ResultExt};
use hashbrown::HashMap;

use crate::error::cmd::CmdError;
use crate::mask::MaskBit;
use crate::state::ShellState;
use sys::fork_cell::ForkCell;
use sys::{ExportedFd, ImportedStr, ScriptText, ShortCStr, Trace};

/// The `NAME` part: the bare-assignment path (`substitute_arg`) on the word's own
/// mask prefix — no IFS splitting, no globbing, the quoting it was written with
/// (task #632 R3; `local`'s value rule, extended to the name).
pub(crate) fn expand_name(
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
pub(crate) fn expand_value(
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
