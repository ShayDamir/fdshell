// mutants: -C --lib -- -E 'test(/^history::expand::scan::/)'

//! The arms the byte behind the `!` opens, each answering the run of bytes its grammar takes: the
//! digits, the name, and the non-empty run every one of them needs. The scanner walks them
//! ([`super::arm`]); the masking rules are the pipeline's own and stay there. Measured against bash
//! 5.3.9 on this host (2026-11-30).

use super::{Found, Kind, QUERY};

/// The `!-n` arm: the sign is part of the number as typed (measured — `!-1` is the previous
/// event and `!-2` the entry before it), and the digit run is what `event` parses.
pub(super) fn negated_arm(line: &[u8], bang: usize, from: usize) -> Option<Found<'_>> {
    let end = run_end(line, from, |b| b.is_ascii_digit())?;
    Some(Found {
        span: bang..end,
        kind: Kind::Number(line.get(bang + 1..end)?),
    })
}

/// The `!?string[?]` arm: the string is a name run, and a `?` right after it closes the
/// designator — measured both ways (`!?needle` and `!?needle?`); the search string is the run
/// alone.
pub(super) fn search_arm(line: &[u8], bang: usize, from: usize) -> Option<Found<'_>> {
    let end = run_end(line, from, is_name_byte)?;
    let span_end = if line.get(end) == Some(&QUERY) {
        end + 1
    } else {
        end
    };
    Some(Found {
        span: bang..span_end,
        kind: Kind::Contains(line.get(from..end)?),
    })
}

/// The `!n` arm: the digit run as typed; `event` decides what the number means.
pub(super) fn number_arm(line: &[u8], bang: usize, from: usize) -> Option<Found<'_>> {
    let end = run_end(line, from, |b| b.is_ascii_digit())?;
    Some(Found {
        span: bang..end,
        kind: Kind::Number(line.get(from..end)?),
    })
}

/// The `!string` arm: the name run behind the `!`, which `event` matches against the entries.
pub(super) fn string_arm(line: &[u8], bang: usize, from: usize) -> Option<Found<'_>> {
    let end = run_end(line, from, is_name_byte)?;
    Some(Found {
        span: bang..end,
        kind: Kind::StartsWith(line.get(from..end)?),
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
