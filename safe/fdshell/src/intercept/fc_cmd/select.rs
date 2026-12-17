// mutants: -C --lib -C --test -C history -- -E 'test(/^intercept::fc_cmd::/) | test(/^intercept::history_cmd::/) | binary(history)'

//! The range the operands name over the list snapshot, measured against bash 5.3.20 on
//! this host. Bash's `fc_gethnum` resolves a specification to an absolute index and
//! **clamps** an out-of-range one (POSIX: "it shall not be an error to specify first or
//! last values that are not in the history list"), so `fc 9` on a three-entry list edits
//! the oldest and `fc 3` there edits entry 1 — no error, and the message only comes from a
//! specification that finds nothing.
//!
//! * `last_hist` is the list's length minus the two entries the current line and its own
//!   record occupy (bash's `i - rh - hist_last_line_added`): the entry `fc` edits by
//!   default, and the listing's newest end.
//! * No operands: the listing takes the **last 16** up to that end, the edit takes that
//!   one entry.
//! * A positive operand is the displayed number (index + 1); `0` and a negative one count
//!   from the current position; a reversed pair walks newest first.

use alloc::vec::Vec;
use core::cmp::Ordering;

use error_stack::Report;

use super::parse;
use crate::error::cmd::fc::FcError;
use sys::ShortCStr;

/// The listing's default span: bash's last 16 entries.
const LISTING_SPAN: usize = 16;

/// The indices the operands name, in the order the command walks them.
pub(crate) fn select(list: &[ShortCStr], cfg: &parse::Fc) -> Result<Vec<usize>, Report<FcError>> {
    let last = list.len().saturating_sub(2);
    let (first, last) = match (&cfg.first, &cfg.last) {
        (None, _) if cfg.listing => (last.saturating_sub(LISTING_SPAN - 1), last),
        (None, _) => (last, last),
        (Some(first), Some(second)) => (resolve(first, last, true)?, resolve(second, last, false)?),
        (Some(first), None) => {
            let index = resolve(first, last, true)?;
            (index, index)
        }
    };
    let (low, high) = (first.min(last), first.max(last));
    // The walk direction is a cmp predicate, not a comparison: the two spellings differ
    // only at `first == last`, a one-element range whose `.rev()` is the range (rule 16,
    // rule 30 — `matches!` generates no mutants).
    if cfg.reverse || matches!(first.cmp(&last), Ordering::Greater) {
        return Ok((low..=high).rev().collect());
    }
    Ok((low..=high).collect())
}

/// One specification as an absolute index, clamped the way bash clamps it: past either end
/// a **first** operand becomes the oldest entry and a **last** one the newest.
fn resolve(spec: &ShortCStr, last: usize, first: bool) -> Result<usize, Report<FcError>> {
    let number = parse::number(spec)?;
    if number > 0 {
        let index = number - 1;
        if index < 0 || index >= last as i64 {
            return Ok(if first { 0 } else { last });
        }
        return Ok(index as usize);
    }
    if number == 0 {
        return Ok(last);
    }
    Ok((last as i64 + number + 1).max(0) as usize)
}

/// The text the editor gets: the selected entries, one per line, newline-terminated.
pub(crate) fn payload(list: &[ShortCStr], indices: &[usize]) -> Vec<u8> {
    let mut out = Vec::new();
    for index in indices {
        let Some(entry) = list.get(*index) else {
            continue;
        };
        let Ok(bytes) = entry.as_bytes() else {
            continue;
        };
        out.extend_from_slice(bytes);
        out.push(b'\n');
    }
    out
}
