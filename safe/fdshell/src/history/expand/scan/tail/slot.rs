// mutants: -C --lib -- -E 'test(/^history::expand::scan::/)'

//! The word-designator slot of a designator: one slot, at the byte the event part ends at,
//! measured against bash 5.3.20 on this host (2026-12-05). It spells `:n`, `:$`, `:^`, `:*`
//! and the ranges `n-m` / `n-$`, and it also reads a range dash that opens the slot — the dash
//! is consumed and answers its left side alone when nothing closes the range
//! (`echo !echoT-b` printed `echo echoTb`: the designator is the name run plus the dash,
//! answering word 0, and the `b` is copied verbatim), with a written right bound when one is
//! there (`echo !echoT-$` answered both of the event's words). A digit run, `$`, `^` (word 1 —
//! the first argument, not word 0) and `*` (words 1 to the end) are the bounds; the bounds
//! themselves are [`crate::history::expand::scan::tail::bound`]'s.

use super::Found;
use crate::history::expand::scan::tail::bound::{closed_bound, digits, digits_end, len_of, value};
use crate::history::expand::words::{Item, Pick, Sel};

/// The byte that opens a slot, the range dash, and the last-word bound.
const COLON: u8 = b':';
const DASH: u8 = b'-';
const DOLLAR: u8 = b'$';

/// The word-designator slot at `at`: a `:`-form, or a range dash whose left side is empty and
/// answers word 0. `None` leaves the slot empty and the designator where it was.
pub(super) fn slot<'a>(line: &'a [u8], at: usize, found: &mut Found<'a>) -> Option<usize> {
    let opener = *line.get(at)?;
    if opener != COLON && opener != DASH {
        return None;
    }
    let from = at.checked_add(1)?;
    let (sel, end) = if opener == DASH {
        dash_only(line, from)?
    } else {
        selector(line, from)?
    };
    found.item = Some(Item {
        text: line.get(at..end)?,
        sel,
    });
    Some(end)
}

/// The selector the bytes after a `:` spell, with the byte it ends at: a digit run, `$`, `^`
/// (word 1) or `*` (words 1 to the end), each extended to a range only by a dash with a written
/// right bound; a dash that closes nothing leaves the selector to answer its left side alone,
/// its byte consumed (`!1:1-`, measured).
fn selector(line: &[u8], from: usize) -> Option<(Sel, usize)> {
    let first = *line.get(from)?;
    if first == b'*' {
        return Some((Sel::Range(Pick::Index(1), None), from.checked_add(1)?));
    }
    let (left, end) = if first.is_ascii_digit() {
        (
            Pick::Index(value(digits(line, from)?)?),
            digits_end(line, from)?,
        )
    } else if first == DOLLAR {
        (Pick::Last, from.checked_add(1)?)
    } else if first == b'^' {
        (Pick::Index(1), from.checked_add(1)?)
    } else {
        return None;
    };
    let dash = line.get(end) == Some(&DASH);
    let right = dash
        .then(|| closed_bound(line, end.checked_add(1)?))
        .flatten();
    Some(match right {
        Some(right) => (
            Sel::Range(left.clone(), Some(right)),
            end.checked_add(1)?
                .checked_add(len_of(line, end.checked_add(1)?)?)?,
        ),
        None if dash => (Sel::One(left), end.checked_add(1)?),
        None => (Sel::One(left), end),
    })
}

/// The dash opening a slot with no left selector: word 0, alone when nothing closes the range
/// (`!echoT-b`, measured), with a written right bound when one is there (`!echoT-$`, measured).
fn dash_only(line: &[u8], from: usize) -> Option<(Sel, usize)> {
    match closed_bound(line, from) {
        Some(right) => Some((
            Sel::Range(Pick::Index(0), Some(right)),
            from.checked_add(len_of(line, from)?)?,
        )),
        None => Some((Sel::One(Pick::Index(0)), from)),
    }
}
