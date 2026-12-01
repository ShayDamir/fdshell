// mutants: -C --lib -- -E 'test(/^history::expand::scan::/)'

//! Which `!` is a designator, and where its text ends — one pass over one physical line,
//! measured against bash 5.3.9 on this host (2026-11-30).
//!
//! The masking rules are the pipeline's own: the single-quote span, the `\X` escape pair and
//! the word-start `#` come from [`ScanState`]/[`boundary`], so the scanner cannot disagree
//! with the tokenizer about what is data. Nothing else masks: double quotes, `$( … )` and
//! backticks all still expand (`echo "!q"` and `echo $(echo !q)` expand, `echo 'q'!x` and
//! `echo \!x` do not — all measured), and a word whose first byte is `#` ends the line
//! (`echo x # !q` runs `echo x`, `echo x#y !q` expands).
//!
//! The byte behind the `!` opens the arm. This module ships the arms task #21 ships — `!!`,
//! `!n`, `!-n`, `!string`, `!?string[?]` — and its strings are the name runs
//! `[A-Za-z0-9_]`, measured: bash's string ends at whitespace, at a word break
//! ([`crate::bytes::word_break`], the one byte set it shares with the tokenizer), and at the
//! punctuation its word-designator and modifier grammar owns (`- : $ * % ^ # @ . = , ! ? / ~
//! [ }`). What follows a designator is copied verbatim here, so those punctuation rows are
//! the follow-up task's measurements; the name-run rows are this task's pins.

use alloc::vec::Vec;
use core::ops::Range;

use crate::scan::{Boundary, ScanState, boundary};

/// The bytes that open an arm, as const patterns for [`arm`].
const BANG: u8 = b'!';
const QUERY: u8 = b'?';
const DASH: u8 = b'-';

/// What a designator asks the list for.
#[derive(Debug, PartialEq)]
pub(crate) enum Kind<'a> {
    /// `!!` — the newest entry: the previous event.
    Previous,
    /// `!n` and `!-n` — the number as typed, its sign included; `event` parses it.
    Number(&'a [u8]),
    /// `!?string[?]` — the newest entry containing the string.
    Contains(&'a [u8]),
    /// `!string` — the newest entry whose text starts with the string.
    StartsWith(&'a [u8]),
}

/// A designator: the bytes it occupies in the line (from the `!`) and what it asks for.
pub(crate) struct Found<'a> {
    pub(crate) span: Range<usize>,
    pub(crate) kind: Kind<'a>,
}

/// The designators of one physical line, in the order they were typed. Bytes an expansion
/// inserts are never re-scanned: the walk resumes past each span, and the inserted text is
/// never re-read (measured — an entry whose own text holds `!!` came back verbatim).
pub(crate) fn designators(line: &[u8]) -> Vec<Found<'_>> {
    let mut state = ScanState::new();
    let mut found: Vec<Found<'_>> = Vec::new();
    let mut at = 0;
    loop {
        // Rule 18's walk: the range's own method ends it, so the bound carries no operator
        // site; the body's tests decide everything else exactly as before.
        if (at..line.len()).is_empty() {
            break;
        }
        if boundary(line, at, &state) == Boundary::Comment {
            break;
        }
        if !state.in_single
            && line.get(at) == Some(&BANG)
            && let Some(found_here) = arm(line, at)
        {
            at = found_here.span.end;
            found.push(found_here);
            continue;
        }
        at = state.advance(line, at);
    }
    found
}

/// The arm the byte behind the `!` opens, `None` when it opens none — which is bash's inert
/// rule for the punctuation with no arm of its own (measured: `!` before a word break, `=`,
/// `(`, `.`, `,` does nothing), and the same answer for the punctuation the follow-up owns.
fn arm(line: &[u8], bang: usize) -> Option<Found<'_>> {
    let next = *line.get(bang.checked_add(1)?)?;
    match next {
        BANG => Some(Found {
            span: bang..bang + 2,
            kind: Kind::Previous,
        }),
        // The punctuation arms consume their own byte, so the text starts one byte later than in
        // the two arms whose text starts on the byte that opened them.
        QUERY => arms::search_arm(line, bang, bang.checked_add(2)?),
        DASH => arms::negated_arm(line, bang, bang.checked_add(2)?),
        _ if next.is_ascii_digit() => arms::number_arm(line, bang, bang.checked_add(1)?),
        // The fold of the name-byte arm into the catch-all (rule 11's duplicate): a byte the
        // guard rejected reached `run_end`, which refuses the empty run and answers `None` —
        // the guard's own answer — so the arm alone carries the rule.
        _ => arms::string_arm(line, bang, bang.checked_add(1)?),
    }
}

mod arms;

#[cfg(test)]
mod tests;
