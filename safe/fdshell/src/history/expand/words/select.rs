// mutants: -C --lib -- -E 'test(/^history::expand::words::/)'

//! Picking one word or a range out of a word list, the bounds read as the scanner parsed
//! them; every shape measured against bash 5.3.20 on this host, 2026-12-05.
//!
//! A single pick is exact: word 0 is the command word, `^` names word 1, `$` the last word.
//! A range is inclusive of both bounds as written — `0-2` gave three words, `1-2` two,
//! `0-$` all of them — and a bound that runs past the list (`1-9`), a reversed pair (`2-1`)
//! or an empty list (the `!#` line prefix can hold no words at all) is the designator's
//! failure, never a short answer, naming the whole designator with its colon
//! (`!1:2-1` → `bash: :2-1: bad word specifier`).

use alloc::vec::Vec;

use error_stack::Report;

use crate::error::cmd::CmdError;
use crate::history::expand::words::{Item, Pick};

/// The word a single pick names: the number, or the last word; `None` when the list has no
/// such word, which is the designator's failure.
pub(super) fn word<'a>(words: &[&'a [u8]], pick: &Pick) -> Option<&'a [u8]> {
    index(words, pick).and_then(|at| words.get(at).copied())
}

/// The words a range covers, both bounds inclusive (`0-2` gave three words, `1-2` two);
/// `to` `None` runs to the end, which is what `*` is (`1-none` gave every word after the
/// command word, `0-none` every word). A reversed or over-long range fails naming the whole
/// designator, exactly as the single-word failure does (both measured).
pub(super) fn range<'a>(
    words: &[&'a [u8]],
    from: &Pick,
    to: Option<&Pick>,
    item: &Item<'a>,
) -> Result<Vec<&'a [u8]>, Report<CmdError>> {
    let first = index(words, from).ok_or_else(|| item.bad())?;
    let end = match to {
        None => words.len().checked_sub(1),
        Some(to) => index(words, to),
    }
    .ok_or_else(|| item.bad())?;
    if end < first {
        return Err(item.bad());
    }
    Ok(words.get(first..=end).ok_or_else(|| item.bad())?.to_vec())
}

/// A bound as a position in the list; `None` when the list has no such word.
fn index(words: &[&[u8]], pick: &Pick) -> Option<usize> {
    match pick {
        Pick::Index(n) => (words.get(*n).is_some()).then_some(*n),
        Pick::Last => words.len().checked_sub(1),
    }
}

#[cfg(test)]
mod tests;
