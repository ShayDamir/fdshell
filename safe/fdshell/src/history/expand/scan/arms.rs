// mutants: -C --lib -- -E 'test(/^history::expand::scan::/)'

//! The arms the byte behind the `!` opens, each answering the run of bytes its grammar takes: the
//! digits, the name, and the non-empty run every one of them needs — except the two punctuation
//! arms, which open the grammar on an empty run and name no event (measured against bash 5.3.20
//! on this host, 2026-12-05: `!-x`, `!?%` and `!-` answered `event not found`, the message naming
//! the whole word). The family arms — the shorthand of the word-designator grammar — live in
//! [`family`]. The scanner walks them ([`super::arm`]); the masking rules are the pipeline's own
//! and stay there.

use alloc::vec::Vec;

use super::{Found, Kind, QUERY};
use crate::bytes::word_break;

/// The `!-n` arm: the sign is part of the number as typed (measured — `!-1` is the previous
/// event and `!-2` the entry before it), and the digit run is what `event` parses. An empty
/// run opens the grammar to the end of the word and names no event (measured 2026-12-05:
/// `echo !-x` and `echo !-` answered `event not found`, naming the whole word).
pub(super) fn negated_arm(line: &[u8], bang: usize, from: usize) -> Option<Found<'_>> {
    let Some(end) = run_end(line, from, |b| b.is_ascii_digit()) else {
        return empty_run_arm(line, bang);
    };
    Some(Found {
        span: bang..end,
        event_end: end,
        kind: Kind::Number(line.get(bang + 1..end)?),
        item: None,
        mods: Vec::new(),
    })
}

/// The `!?string[?]` arm: the string is a name run, and a `?` right after it closes the
/// designator — measured both ways (`!?needle` and `!?needle?`); the search string is the run
/// alone. An empty run opens the grammar to the end of the word and names no event (measured
/// 2026-12-05: `echo !?%` and `echo !?%y` answered `event not found`, naming the whole word).
pub(super) fn search_arm(line: &[u8], bang: usize, from: usize) -> Option<Found<'_>> {
    let Some(end) = run_end(line, from, is_name_byte) else {
        return empty_run_arm(line, bang);
    };
    let span_end = if line.get(end) == Some(&QUERY) {
        end + 1
    } else {
        end
    };
    Some(Found {
        span: bang..span_end,
        event_end: span_end,
        kind: Kind::Contains(line.get(from..end)?),
        item: None,
        mods: Vec::new(),
    })
}

/// The `!n` arm: the digit run as typed; `event` decides what the number means.
pub(super) fn number_arm(line: &[u8], bang: usize, from: usize) -> Option<Found<'_>> {
    let end = run_end(line, from, |b| b.is_ascii_digit())?;
    Some(Found {
        span: bang..end,
        event_end: end,
        kind: Kind::Number(line.get(from..end)?),
        item: None,
        mods: Vec::new(),
    })
}

/// The `!string` arm: the name run behind the `!`, which `event` matches against the entries.
/// The run must not be empty; where it stops at the tail grammar's punctuation, [`super::tail`]
/// parses what follows and the failure message still names this run alone (measured 2026-12-05:
/// `echo !seed-with` answered `bash: !seed: event not found`).
pub(super) fn string_arm(line: &[u8], bang: usize, from: usize) -> Option<Found<'_>> {
    let end = run_end(line, from, is_name_byte)?;
    Some(Found {
        span: bang..end,
        event_end: end,
        kind: Kind::StartsWith(line.get(from..end)?),
        item: None,
        mods: Vec::new(),
    })
}

/// The arm an empty run opens: the designator covers the whole word — to the tokenizer's own
/// word break — and names no event, so the lookup answers the failure, naming the whole word
/// (measured 2026-12-05: `echo !-x`, `echo !-`, `echo !-x.y`, `echo !?%` and `echo !?%y`).
fn empty_run_arm(line: &[u8], bang: usize) -> Option<Found<'_>> {
    let rest = line.get(bang..)?;
    let end = bang
        + rest
            .iter()
            .position(|b| word_break(*b))
            .unwrap_or(rest.len());
    Some(Found {
        span: bang..end,
        event_end: end,
        kind: Kind::Nothing,
        item: None,
        mods: Vec::new(),
    })
}

/// The end of the run of bytes `keep` accepts, starting at `from`; `None` when the byte at
/// `from` is not one of them (the run must not be empty).
fn run_end(line: &[u8], from: usize, keep: fn(u8) -> bool) -> Option<usize> {
    let rest = line.get(from..)?;
    let stopped = rest.iter().position(|b| !keep(*b)).unwrap_or(rest.len());
    (stopped > 0).then_some(from + stopped)
}

/// A byte of a designator's name: bash's string grammar, measured to keep letters, digits and
/// `_` together and to stop at everything else.
pub(super) fn is_name_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

pub(crate) mod family;
