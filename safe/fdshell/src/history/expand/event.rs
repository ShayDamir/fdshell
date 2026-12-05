// mutants: -C --lib -- -E 'test(/^history::expand::event::/)'

//! The list lookups behind the designators, measured against bash 5.3.9 on this host
//! (2026-11-30) with a seeded list (`FOUNDSTART x`, `echo other`) so each arm answers on its
//! own terms.
//!
//! Every arm searches from the **newest** end — the previous event first — and never considers
//! the line being typed: bash's `!FOUNDSTART` on a line that itself starts with the string
//! still answered the seeded event, and the current line never came back. The list is the
//! history list at the moment the line finished being read: the startup read's entries are
//! part of it, and they carry the event numbers `!n` means (the oldest entry is event 1 — the
//! same numbers the `history` builtin will print, epic #198's list).
//!
//! A designator that finds nothing **runs nothing**: bash answers `bash: !q: event not found`,
//! the line is executed by neither the shell nor the prompt's own record, the command counter
//! does not move, and `$?` keeps its old value — the failure message names the designator
//! exactly as it was typed, quotes and closing `?` included.

use alloc::vec::Vec;

use error_stack::{Report, ResultExt, bail};
use sys::ShortCStr;

use crate::error::cmd::CmdError;
use crate::history::expand::as_typed;
use crate::history::expand::scan::{Found, Kind};
use crate::parse::numarg::{LEGAL_NUMBER, decimal};

/// The text the event part names — the entry's own text, the line so far for `!#`, or the
/// failure that names the event part exactly as typed. The word designators and modifiers
/// that may ride on the back are not the event's business: the failure names the event part
/// only (`!seed:b` → `bash: !seed: event not found`, measured 2026-12-05).
pub(crate) fn named(
    found: &Found<'_>,
    line: &[u8],
    list: &[ShortCStr],
) -> Result<Vec<u8>, Report<CmdError>> {
    if matches!(found.kind, Kind::CurrentLine) {
        let so_far = line
            .get(..found.span.start)
            .ok_or(Report::new(CmdError::Never))?;
        return Ok(so_far.to_vec());
    }
    let Some(entry) = lookup(found, list) else {
        let typed = line
            .get(found.span.start..found.event_end)
            .ok_or(Report::new(CmdError::Never))?;
        bail!(CmdError::EventNotFound(as_typed(typed)?));
    };
    Ok(entry.as_bytes().change_context(CmdError::Never)?.to_vec())
}

/// The entry the arm asks for, `None` when the list answers nothing — and bash's answer then
/// is the message, not an empty string (measured). An empty run opens its arm and answers
/// nothing (measured 2026-12-05: `echo !-x`, `echo !?%`, `echo !-` each answered the event
/// failure naming the whole word); `!#` is answered by [`named`] itself, before the list.
fn lookup<'a>(found: &Found<'_>, list: &'a [ShortCStr]) -> Option<&'a ShortCStr> {
    match &found.kind {
        Kind::Previous => list.last(),
        Kind::Number(text) => numbered(text, list),
        Kind::Contains(string) => list.iter().rev().find(|entry| entry.contains_bytes(string)),
        Kind::StartsWith(string) => list.iter().rev().find(|entry| entry.starts_with(string)),
        Kind::Nothing | Kind::CurrentLine => None,
    }
}

/// The numbered arms: `!n` is the entry whose event number is `n`, the list's order with the
/// startup read's entries included; `!0` answers nothing (measured). `!-n` counts back from
/// the previous event — the newest end — which is what makes `!-1` the same entry as `!!`.
fn numbered<'a>(text: &[u8], list: &'a [ShortCStr]) -> Option<&'a ShortCStr> {
    let number = decimal(text, &LEGAL_NUMBER)?;
    // The sign predicate, not a comparison: `!0` answers nothing on both sides (measured),
    // so no test can split a `>` mutant — rule 16's shape.
    if number.is_positive() {
        let index = usize::try_from(number).ok()?.checked_sub(1)?;
        return list.get(index);
    }
    let back = usize::try_from(number.checked_neg()?).ok()?;
    list.get(list.len().checked_sub(back)?)
}

#[cfg(test)]
mod tests;
