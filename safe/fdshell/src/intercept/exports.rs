// mutants: -C --lib -C --test -C envvars -- -E 'binary(envvars)'

//! `export [NAME[=value] …]` — the declaration surface. Each operand's **value**
//! runs the assignment substitution pass (`substitute_arg`, `Join::Text`: no
//! re-splitting, no globbing) and is traced like any shell assignment, so
//! `export x="$(echo OUT)"` stores `OUT` exactly as a plain assignment does
//! (task #667), and its **name** runs the same pass on the word's own mask prefix
//! (task #632 R3, the `local` rule extended), so `export "$n"` names `x`. A bare
//! `NAME` carries no value to expand. The consumed words travel back expanded
//! (task #712), so `$_` is bash's `x=hi` for `export x=$v`.

use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use hashbrown::HashMap;

use crate::error::cmd::CmdError;
use crate::mask::MaskBit;
use crate::parse::{CommandLine, name_mask, name_spans, value_mask, value_spans};
use crate::state::ShellState;
use sys::fork_cell::ForkCell;
use sys::{ExportedFd, ImportedStr, ScriptText, ShortCStr, Trace};

pub(crate) fn run_export(
    line: &[u8],
    cmdline: &CommandLine,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Option<Vec<ShortCStr>>, Report<CmdError>> {
    super::validation::validate_intercept(line, "export", cmdline)?;
    // The expansion re-borrows the `ForkCell` — the substitution forks, and
    // `assign_origin` reads state — so it runs **before** the state borrow, never
    // across it (LESSONS: "Never hold a ForkCell borrow across a recursive call
    // that re-borrows"; the `run_local`/`run_hash` shape).
    let words = expand_words(cmdline, text, cell)?;
    // bash's `$_` is the last argument **after** expansion (task #712): the
    // consumed words rebuilt from their expanded values.
    let consumed: Vec<ShortCStr> = words
        .iter()
        .map(|(name, value)| crate::exports::named(name, value.as_ref()))
        .collect();
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    let rejected =
        crate::exports::handle_export(&words, &mut state).change_context(CmdError::ExportName)?;
    // bash answers 1 for a call whose operand it rejected, and 0 otherwise
    // (task #166); the script keeps running either way.
    state.set_last_exit(if rejected { 1 } else { 0 });
    Ok(Some(consumed))
}

/// One word per operand: the expanded name and the expanded value. The word's
/// mask comes from `args_mask` by index (never `zip`); the name takes the mask's
/// prefix and the value the mask and spans **sliced at the `=`** — the one place
/// that offset exists (`parse/envassign/value.rs`), and both halves are expanded
/// with the quoting they were written with (task #632 R3).
fn expand_words(
    cmdline: &CommandLine,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<(ShortCStr, Option<ImportedStr>)>, Report<CmdError>> {
    let mut cache: HashMap<ShortCStr, ExportedFd> = HashMap::new();
    let mut words = Vec::new();
    let (masks, spans_at) = (cmdline.args_mask.as_slice(), cmdline.args_span.as_slice());
    for (i, word) in cmdline.args.iter().enumerate() {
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
