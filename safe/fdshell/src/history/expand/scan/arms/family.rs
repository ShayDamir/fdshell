// mutants: -C --lib -- -E 'test(/^history::expand::scan::/)'

//! The two arms that stand on the word-designator grammar's own shorthand, measured against
//! bash 5.3.20 on this host (2026-12-05), one designator per session against a known event.
//! The family arm names the previous event plus the one designator its byte stands for; the
//! line arm names the line being typed, and is the only arm that asks no list lookup.

use alloc::vec::Vec;

use super::{Found, Kind};
use crate::history::expand::words::{Item, Sel};

/// The family arm: the previous event plus the one word designator the arm's byte is, each
/// measured as its own session (`echo !$` answered `last`, `echo !^` answered `qword`, `echo !*`
/// answered `qword 'quoted two' last` — all against the seeded event
/// `echo  qword  'quoted two'  last`, 2026-12-05).
pub(crate) fn previous(line: &[u8], bang: usize, sel: Sel) -> Option<Found<'_>> {
    let end = bang.checked_add(2)?;
    let text = line.get(bang + 1..end)?;
    Some(Found {
        span: bang..end,
        event_end: end,
        kind: Kind::Previous,
        item: Some(Item { text, sel }),
        mods: Vec::new(),
    })
}

/// The `!#` arm: the line being typed, as far as the designator has reached — the arm answers
/// no lookup, the caller's own line is the text (measured 2026-12-05: `echo !#` printed
/// `echo echo ` and `echo a!#` printed `aecho a`).
pub(crate) fn current_line(bang: usize) -> Option<Found<'static>> {
    let end = bang.checked_add(2)?;
    Some(Found {
        span: bang..end,
        event_end: end,
        kind: Kind::CurrentLine,
        item: None,
        mods: Vec::new(),
    })
}
