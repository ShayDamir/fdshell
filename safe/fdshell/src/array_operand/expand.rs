// mutants: -C --lib -C --test -C arrays -C --test -C declare -C --test -C envvars -C --test -C local -- -E 'test(/^array_operand::/) | binary(arrays) | binary(declare) | binary(envvars) | binary(local)'

//! The expansion an operand carries (task #800): the plain word's two halves,
//! and a region's element words through the argument pipeline.
//!
//! The scalar arm is the word pass `intercept/exports/expand.rs` already owned —
//! the name on the word's own mask prefix, the value on the mask and spans
//! sliced at the `=` — so `declare "$n"` still names what `n` holds and
//! `declare x="$(echo OUT)"` still stores `OUT` exactly as a plain assignment
//! does (tasks #632 R3, #667). The region arm is the **statement arm's** element
//! rule (task #422): every element word runs `substitute_args` with its own mask,
//! spans and quoted flag, so substitution, `IFS` splitting and globbing come
//! free, and each keeps the trace its own word earns.

use alloc::vec::Vec;

use core::slice;
use error_stack::{Report, ResultExt};
use hashbrown::HashMap;
use sys::fork_cell::ForkCell;
use sys::{ExportedFd, ImportedStr, ScriptText, ShortCStr, Trace};

use crate::error::cmd::CmdError;
use crate::intercept::exports::expand::{expand_name, expand_value};
use crate::parse::array_literal::words::WordRef;
use crate::parse::{ArrayAssign, ArrayWord, name_mask, name_spans, value_mask, value_spans};
use crate::state::ShellState;

use super::Operand;

/// The plain `NAME[=value]` operand, expanded: the name through the bare
/// assignment path on the word's mask prefix (no IFS splitting, no globbing), the
/// value through the same path with the `=`-sliced mask and spans, traced by
/// [`crate::run_origin::assign_origin`] exactly like a plain assignment.
pub(super) fn scalar(
    word: &WordRef,
    text: &ScriptText,
    cache: &mut HashMap<ShortCStr, ExportedFd>,
    cell: &ForkCell<ShellState>,
) -> Result<Operand, Report<CmdError>> {
    let split = word.text.split_once_byte(b'=').map(|(n, v)| (n, Some(v)));
    let (name, raw) = split.unwrap_or_else(|| (word.text.clone(), None));
    let expanded = expand_name(
        &name,
        name_mask(word.mask, name.len()),
        name_spans(word.spans, name.len()).as_slice(),
        cache,
        cell,
    )?;
    let value = expand_value(
        raw,
        &value_mask(word.mask, name.len()),
        &value_spans(word.spans, name.len()),
        text,
        cache,
        cell,
    )?;
    Ok(Operand::Word(expanded, value))
}

/// One region's elements, in the order the words were written, each with the
/// origin its own word earned. Indices are then sequential from 0 — the store's
/// job, not this walk's.
pub(crate) fn elements(
    assign: &ArrayAssign,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<ImportedStr>, Report<CmdError>> {
    let mut out: Vec<ImportedStr> = Vec::new();
    for word in &assign.elements {
        out.extend(element(word, text, cell)?);
    }
    Ok(out)
}

/// One element word through the argument pipeline: its own mask, spans and
/// quoted flag, one element per field the pipeline produces (`a=(x y)` is two
/// elements, `a=("x y")` one).
fn element(
    word: &ArrayWord,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<ImportedStr>, Report<CmdError>> {
    let fields = crate::substitute::substitute_args(
        slice::from_ref(&word.text),
        slice::from_ref(&word.mask),
        slice::from_ref(&word.spans),
        slice::from_ref(&word.quoted),
        cell,
    )
    .change_context(CmdError::Resolve)?;
    let origin = crate::run_origin::assign_origin(&word.text, text.origin.clone(), cell)?;
    Ok(fields
        .into_iter()
        .map(|field| ImportedStr::new(field, Trace::at(text.start, origin.clone())))
        .collect())
}
