#![allow(clippy::unwrap_used)]

use alloc::{vec, vec::Vec};
use core::ops::Range;

use super::{Kind, designators};

/// The arms that need no list: `!!` the newest entry, `!3` the number as typed, `!-2` with the
/// sign part of the number as typed (measured 2026-11-30 against the seeded list
/// `FOUNDSTART x` / `echo other`: `!-1` answers the newest entry and `!-2` the one before it).
#[test]
fn the_arms_without_a_lookup() {
    assert_eq!(pairs(b"echo !!"), vec![(5..7, Kind::Previous)]);
    assert_eq!(pairs(b"echo !3"), vec![(5..7, Kind::Number(b"3"))]);
    assert_eq!(pairs(b"echo !-2"), vec![(5..8, Kind::Number(b"-2"))]);
}

/// The two string arms, and the name run `[A-Za-z0-9_]`: an underscore joins the run (measured —
/// `!FOUND_FULL` found the seeded `FOUND_FULL x`), and the `?` arm's closing `?` is consumed when
/// one is there and not when it is not (measured both ways). `!0` is a number, and `event` answers
/// nothing for it (measured) — the scanner only finds it.
#[test]
fn the_two_string_arms() {
    assert_eq!(pairs(b"echo !abc"), vec![(5..9, Kind::StartsWith(b"abc"))]);
    assert_eq!(
        pairs(b"echo !na_me"),
        vec![(5..11, Kind::StartsWith(b"na_me"))]
    );
    assert_eq!(
        pairs(b"echo !?needle?"),
        vec![(5..14, Kind::Contains(b"needle"))]
    );
    assert_eq!(
        pairs(b"echo !?needle"),
        vec![(5..13, Kind::Contains(b"needle"))]
    );
    assert_eq!(pairs(b"echo !0"), vec![(5..7, Kind::Number(b"0"))]);
}

/// What masks and what does not, all measured: a `!` inside a single-quote span, an escape pair and
/// a word-start `#` mask a designator (`echo '!!'`, `echo \\!x` and `echo x # !q` run as typed);
/// double quotes, `$( … )`, backticks and the bytes **after** a closed single-quote span do not —
/// `echo 'q'!FOUNDSTART z!FOUNDSTART` expanded both of its designators (measured). Inside double
/// quotes the designator's name ends at the closing quote, which is what makes `echo "!q"` name
/// `!q` (measured).
#[test]
fn what_masks_and_what_does_not() {
    assert_eq!(pairs(b"echo 'q!x'"), Vec::new());
    assert_eq!(pairs(b"echo \\!x"), Vec::new());
    assert_eq!(pairs(b"echo 'q'!x"), vec![(8..10, Kind::StartsWith(b"x"))]);
    assert_eq!(pairs(b"echo \"!q\""), vec![(6..8, Kind::StartsWith(b"q"))]);
    assert_eq!(
        pairs(b"echo $(echo !x)"),
        vec![(12..14, Kind::StartsWith(b"x"))]
    );
    assert_eq!(
        pairs(b"echo `echo !x`"),
        vec![(11..13, Kind::StartsWith(b"x"))]
    );
    assert_eq!(
        pairs(b"echo \"!x y\""),
        vec![(6..8, Kind::StartsWith(b"x"))]
    );
}

/// A `#` at a word start ends the line for the scanner — the pipeline's own rule
/// (`echo x # !q` runs `echo x`, measured) — and a `#` inside a word does not (`echo x#y !q`
/// expands, measured).
#[test]
fn a_word_start_hash_ends_the_line() {
    assert_eq!(pairs(b"echo x # !q"), Vec::new());
    assert_eq!(pairs(b"echo x#y !q"), vec![(9..11, Kind::StartsWith(b"q"))]);
}

/// Several designators on one line are each found, in the order they were typed, and a span is
/// never rescanned: `!!!!` is two designators, not three (measured: several designators each
/// expand, and the bytes an expansion inserts are never re-read).
#[test]
fn several_designators_in_order() {
    assert_eq!(
        pairs(b"echo !!!! "),
        vec![(5..7, Kind::Previous), (7..9, Kind::Previous)]
    );
    assert_eq!(
        pairs(b"echo !abc z!abc"),
        vec![
            (5..9, Kind::StartsWith(b"abc")),
            (11..15, Kind::StartsWith(b"abc"))
        ]
    );
    assert_eq!(
        pairs(b"echo \"!q\" y!FOUNDSTART"),
        vec![
            (6..8, Kind::StartsWith(b"q")),
            (11..22, Kind::StartsWith(b"FOUNDSTART"))
        ]
    );
}

/// A designator needs a name: a `!` with nothing behind it, or a `!` before punctuation that
/// opens no arm, is data (measured: `echo !` runs as typed). The punctuation set bash's
/// word-designator and modifier grammar owns — `- : $ * % ^ # @` and `. = , ! ? / ~ [ }` — stops
/// the name run here, so a designator whose text would cross one of those bytes is the follow-up
/// task's measurement; this pins where the run stops. The `(` of `echo !(x)` is the third byte of
/// the inert set the scanner documents (a word break, `=` and `(`); it opens no arm either, and the
/// line runs as typed — measured, bash answers `syntax error near unexpected token '('` there (its
/// extglob is off, so the `(` is parsed as a token, which is what an inert designator leaves behind)
/// and both shells store the line verbatim.
#[test]
fn a_designator_needs_a_name() {
    assert_eq!(pairs(b"echo !"), Vec::new());
    assert_eq!(pairs(b"echo !."), Vec::new());
    assert_eq!(pairs(b"echo !(x)"), Vec::new());
    assert_eq!(
        pairs(b"echo A!FOUNDSTART.rest"),
        vec![(6..17, Kind::StartsWith(b"FOUNDSTART"))]
    );
}

/// The designators of `line` as `(span, kind)` pairs, so each row pins the span the bytes occupy
/// as well as the arm they open.
fn pairs(line: &[u8]) -> Vec<(Range<usize>, Kind<'_>)> {
    designators(line)
        .into_iter()
        .map(|found| {
            let super::Found { span, kind, .. } = found;
            (span, kind)
        })
        .collect()
}

/// The arm an empty run opens: the two punctuation arms need no run, and a designator whose run is
/// empty covers the **whole word** and names no event — `echo !-x`, `echo !?%` and `echo !-` each
/// answered `event not found`, the message naming the whole word (measured 2026-12-05, and the arm
/// that has a run names the run alone: `echo !seed-with` answered `!seed: event not found`). The
/// word here ends at the tokenizer's own word break, so the three rows end where their words do.
#[test]
fn an_empty_run_opens_the_grammar_to_the_word_end() {
    assert_eq!(pairs(b"echo !-x"), vec![(5..8, Kind::Nothing)]);
    assert_eq!(pairs(b"echo !?%"), vec![(5..8, Kind::Nothing)]);
    assert_eq!(pairs(b"echo !-"), vec![(5..7, Kind::Nothing)]);
    assert_eq!(pairs(b"echo !-x y"), vec![(5..8, Kind::Nothing)]);
    assert_eq!(pairs(b"echo !?%y"), vec![(5..9, Kind::Nothing)]);
}
