// mutants: -C --lib -- -E 'test(/^history::policy::/)'

//! The list's policy, **pure**: the bound a variable answers, the `HISTCONTROL`
//! table, the trim, and the recall's index walk. Everything here decides on data
//! it is handed — the numbers the measurements gave (bash 5.3.9 on this host,
//! 2026-11-25, dated in each rule) — so no syscall and no `ShellState` borrow
//! reaches it and every rule is pinnable in-process (the LESSONS recipe behind
//! `repl/line/session/seams.rs`). The bounds' grammar is the one bash uses for
//! these variables (`numarg`'s `LEGAL_NUMBER`, LESSONS: "Builtin numeric
//! arguments name a bash grammar").

use alloc::vec::Vec;

use sys::ShortCStr;

use crate::parse::numarg::{LEGAL_NUMBER, decimal};

/// A bound: keep at most `Keep(n)` from the newest end, keep everything, or
/// record nothing at all (measured: `HISTSIZE=0` records nothing).
pub(crate) enum Bound {
    Keep(usize),
    All,
    RecordsNone,
}

/// The bound `value` answers, with the two answers a bare name has: what an
/// **unset** name means, and what a parsed **zero** means (`HISTSIZE=0` records
/// nothing; `HISTFILESIZE=0` truncates the file to zero lines, both measured).
/// A parseable number `> 0` bounds at the number, and a parseable negative or an
/// unparseable value is no bound — measured on 701 commands: `HISTSIZE=-1` and
/// `HISTSIZE=abc` keep all 701, and `HISTSIZE=3abc` is not `3`.
pub(crate) fn bound(value: Option<&ShortCStr>, unset: Bound, zero: Bound) -> Bound {
    let Some(text) = value else {
        return unset;
    };
    let number = text
        .as_bytes()
        .ok()
        .and_then(|bytes| decimal(bytes, &LEGAL_NUMBER));
    match number {
        Some(number) if number > 0 => Bound::Keep(usize::try_from(number).unwrap_or(usize::MAX)),
        Some(0) => zero,
        _ => Bound::All,
    }
}

impl Bound {
    /// Keep the last `bound` entries, dropping the oldest (measured: `HISTSIZE=3` with
    /// six commands leaves the last three).
    pub(crate) fn trim(&self, list: &mut Vec<ShortCStr>) {
        let Bound::Keep(keep) = self else {
            return;
        };
        let dropped = list.len().saturating_sub(*keep);
        list.drain(..dropped);
    }
}

/// The `HISTCONTROL` table, measured: `ignoredups` and `ignorespace` are separate
/// flags, `ignoreboth` is both of them, `:` separates the words, and a word bash
/// does not know does nothing (`bogus` is inert, and so is `ignoredupe` — bash's
/// manual lists it as a synonym this build does not accept).
pub(crate) struct Control {
    pub(crate) ignore_space: bool,
    pub(crate) ignore_dups: bool,
}

/// The table `value` spells; an unset `HISTCONTROL` is the default, which is no
/// flags at all (measured: with it unset, duplicates and leading spaces are
/// recorded like everything else).
pub(crate) fn control(value: Option<&ShortCStr>) -> Control {
    let mut out = Control {
        ignore_space: false,
        ignore_dups: false,
    };
    let Some(text) = value else {
        return out;
    };
    for word in text.split(b':') {
        if word.eq_bytes(b"ignoredups") || word.eq_bytes(b"ignoreboth") {
            out.ignore_dups = true;
        }
        if word.eq_bytes(b"ignorespace") || word.eq_bytes(b"ignoreboth") {
            out.ignore_space = true;
        }
    }
    out
}

/// Whether `line` enters the list — the policy's answer; the caller appends.
/// `ignorespace` skips a line that starts with a space, and `ignoredups` skips a
/// line that duplicates the entry **immediately before it** (measured: a duplicate
/// of an earlier entry is kept, so `a`, `b`, `a` all stay and only a second `a`
/// right after an `a` is dropped).
pub(crate) fn record(control: &Control, list: &[ShortCStr], line: &ShortCStr) -> bool {
    if control.ignore_space && line.starts_with(b" ") {
        return false;
    }
    let duplicate = control.ignore_dups && list.last().is_some_and(|last| last.eq(line));
    !duplicate
}

/// The direction the recall walks: `Up` is `key!Up`, `Down` is `key!Down`.
#[derive(Clone, Copy)]
pub(crate) enum Direction {
    Up,
    Down,
}

/// The recall's walk, measured on a pty: from the bottom (`position` is `None`)
/// `Up` is the newest entry; each further `Up` is the entry before that and the
/// top answers nothing; `Down` walks back and the bottom slot answers the line
/// that was there before the first movement — including an empty one; a `Down`
/// from the bottom answers nothing.
pub(crate) fn recall(
    list: &[ShortCStr],
    position: Option<usize>,
    direction: Direction,
    saved: &[u8],
) -> Option<Vec<u8>> {
    match (position, direction) {
        (None, Direction::Up) => newest(list),
        (Some(index), Direction::Up) => list.get(index.checked_sub(1)?).and_then(bytes),
        (None, Direction::Down) => None,
        (Some(index), Direction::Down) => Some(match list.get(index + 1) {
            Some(entry) => bytes(entry)?,
            None => saved.to_vec(),
        }),
    }
}

/// The newest entry, and one entry's bytes — both answers `None` when there is nothing
/// to answer, which the measured rules read as "the key does nothing".
fn newest(list: &[ShortCStr]) -> Option<Vec<u8>> {
    bytes(list.last()?)
}

/// the bytes of a stored entry
fn bytes(entry: &ShortCStr) -> Option<Vec<u8>> {
    entry.as_bytes().ok().map(|bytes| bytes.to_vec())
}

#[cfg(test)]
mod tests;
