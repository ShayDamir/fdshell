// mutants: -C --lib -- -E 'test(/^history::expand::scan::/)'

//! Which `!` is a designator, and where its text ends — one pass over one physical line,
//! measured against bash 5.3.9 on this host (2026-11-30) for the arms task #21 ships and
//! against bash 5.3.20 (2026-12-05) for the tail this task adds.
//!
//! The masking rules are the pipeline's own: the single-quote span, the `\X` escape pair and
//! the word-start `#` come from [`ScanState`]/[`boundary`], so the scanner cannot disagree
//! with the tokenizer about what is data. Nothing else masks: double quotes, `$( … )` and
//! backticks all still expand (`echo "!q"` and `echo $(echo !q)` expand, `echo 'q'!x` and
//! `echo \!x` do not — all measured), and a word whose first byte is `#` ends the line
//! (`echo x # !q` runs `echo x`, `echo x#y !q` expands).
//!
//! The byte behind the `!` opens the arm. The name runs are `[A-Za-z0-9_]`, and a run stops
//! at the punctuation the word-designator and modifier grammar owns (`- : $ * % ^ # @ . = ,
//! ! ? / ~ [ }`) — measured what follows then does: `echo !echoT-b` printed `echo echoTb`,
//! so the designator ends its name at the dash and the tail `[tail]` parses from there,
//! while `echo !seed-with` answered the event failure naming the name run alone. The family
//! arms `!$`, `!^`, `!*` and `!#` are the shorthand of that grammar on the previous event
//! and on the line being typed, each measured in `[tail]`.

use alloc::vec::Vec;
use core::ops::Range;

use crate::history::expand::{modifiers, words};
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
    /// An arm whose run is empty opens the grammar but names no event: `echo !-x`, `echo !?%`
    /// and `echo !-` each answered `event not found`, the message naming the whole word
    /// (measured 2026-12-05) — the arm that has a run names the run, and the two answers
    /// differ, so the rows are separate.
    Nothing,
    /// `!#` — the line being typed, as far as the designator has reached (measured:
    /// `echo !#` printed `echo echo ` — the designator answered the bytes before it).
    CurrentLine,
}

/// A designator: the bytes it occupies in the line (from the `!`, its word designator and
/// modifier chain included), and the parts the failure messages name separately — `event_end`
/// ends the event part, the name run a failed lookup names.
#[derive(Debug, PartialEq)]
pub(crate) struct Found<'a> {
    pub(crate) span: Range<usize>,
    pub(crate) event_end: usize,
    pub(crate) kind: Kind<'a>,
    pub(crate) item: Option<words::Item<'a>>,
    pub(crate) mods: Vec<modifiers::Mod<'a>>,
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
            && let Some(mut found_here) = arm(line, at)
        {
            tail::extend(line, &mut found_here);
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
/// `(`, `.`, `,` does nothing — the run each arm needs is what decides).
fn arm(line: &[u8], bang: usize) -> Option<Found<'_>> {
    let next = *line.get(bang.checked_add(1)?)?;
    match next {
        BANG => {
            // The arm's own end, computed once: the walk hands every designator to
            // [`tail::extend`], which recomputes `span.end`, so a second arithmetic site here
            // would be a mutant nothing test can see.
            let end = bang.checked_add(2)?;
            Some(Found {
                span: bang..end,
                event_end: end,
                kind: Kind::Previous,
                item: None,
                mods: Vec::new(),
            })
        }
        // The punctuation arms consume their own byte, so the text starts one byte later than in
        // the two arms whose text starts on the byte that opened them. An arm whose run is empty
        // opens the grammar to the end of the word and names no event (measured 2026-12-05).
        QUERY => arms::search_arm(line, bang, bang.checked_add(2)?),
        DASH => arms::negated_arm(line, bang, bang.checked_add(2)?),
        _ if next.is_ascii_digit() => arms::number_arm(line, bang, bang.checked_add(1)?),
        // The family arms are the word-designator grammar's shorthand on the previous event:
        // each measured one designator per session, against a known last event.
        b'$' => arms::family::previous(line, bang, words::Sel::One(words::Pick::Last)),
        b'^' => arms::family::previous(line, bang, words::Sel::One(words::Pick::Index(1))),
        b'*' => arms::family::previous(line, bang, words::Sel::Range(words::Pick::Index(1), None)),
        b'#' => arms::family::current_line(bang),
        // The fold of the name-byte arm into the catch-all (rule 11's duplicate): a byte the
        // guard rejected reached `run_end`, which refuses the empty run and answers `None` —
        // the guard's own answer — so the arm alone carries the rule.
        _ => arms::string_arm(line, bang, bang.checked_add(1)?),
    }
}

mod arms;
mod tail;

#[cfg(test)]
mod tests;
