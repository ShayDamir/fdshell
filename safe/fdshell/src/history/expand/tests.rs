#![allow(clippy::unwrap_used)]

use alloc::string::ToString;
use alloc::{vec, vec::Vec};
use core::ffi::CStr;

use sys::ShortCStr;

use super::expand;

/// The seed of the measurement runs (bash 5.3.9 on this host, 2026-11-30), oldest entry first —
/// the list `FOUNDSTART x` / `echo other` every measured row was typed into.
fn list() -> Vec<ShortCStr> {
    vec![word(c"FOUNDSTART x"), word(c"echo other")]
}

/// Nothing expanded answers `None` and prints nothing — bash echoes no line it did not change
/// (measured). The pair pins the same line with a designator on it, expanded and printed: the
/// measured row `echo A!FOUNDSTART rest` answered `echo AFOUNDSTART x rest`.
#[test]
fn only_a_changed_line_is_printed() {
    let mut printed = Vec::new();
    assert_eq!(expand(b"echo plain", &list(), &mut printed).unwrap(), None);
    assert!(printed.is_empty());

    let mut printed = Vec::new();
    let answer = expand(b"echo A!FOUNDSTART rest", &list(), &mut printed).unwrap();
    assert_eq!(
        bytes_of(&answer.unwrap()),
        b"echo AFOUNDSTART x rest".to_vec()
    );
    assert_eq!(printed, b"echo AFOUNDSTART x rest\n".to_vec());
}

/// A heredoc **body** line is inert: measured, bash read `cat <<EOF !FOUNDSTART` /
/// `body !FOUNDSTART line` / `EOF`, printed the expanded command line, left the body line exactly
/// as typed, and stored the input that way. A here-string word is not a body line: `echo
/// A!FOUNDSTART <<< z` ran expanded (measured), so the two shapes cannot be merged.
#[test]
fn a_heredoc_body_line_is_inert() {
    let mut printed = Vec::new();
    assert_eq!(
        expand(
            b"cat <<EOF\nbody !FOUNDSTART line\nEOF",
            &list(),
            &mut printed
        )
        .unwrap(),
        None
    );
    assert!(printed.is_empty());

    let mut printed = Vec::new();
    let answer = expand(b"echo body !FOUNDSTART line", &list(), &mut printed).unwrap();
    assert_eq!(
        bytes_of(&answer.unwrap()),
        b"echo body FOUNDSTART x line".to_vec()
    );

    // fdshell copies the tail verbatim, so the operator stays. bash's answer was
    // `echo AFOUNDSTART x z` — its reconstruction drops the here-string operator (measured
    // 2026-11-30) — and that punctuation belongs to the follow-up task, as the README lists it.
    let mut printed = Vec::new();
    let answer = expand(b"echo A!FOUNDSTART <<< z", &list(), &mut printed).unwrap();
    assert_eq!(
        bytes_of(&answer.unwrap()),
        b"echo AFOUNDSTART x <<< z".to_vec()
    );
}

/// The row right after a terminated heredoc is an ordinary command line again: the body region covers
/// the body and the delimiter line, and the line under the terminator expands. Measured
/// (`cat <<EOF` / `body` / `EOF` / `echo !FOUNDSTART`, same seed): bash printed `echo FOUNDSTART x`,
/// ran it, and stored the expanded row; fdshell does the same — the body line above stays exactly as
/// typed, so only this line is printed.
#[test]
fn the_line_after_a_heredoc_terminator_is_an_ordinary_line() {
    let mut printed = Vec::new();
    let answer = expand(
        b"cat <<EOF\nbody\nEOF\necho !FOUNDSTART",
        &list(),
        &mut printed,
    )
    .unwrap();
    assert_eq!(
        bytes_of(&answer.unwrap()),
        b"cat <<EOF\nbody\nEOF\necho FOUNDSTART x".to_vec()
    );
    assert_eq!(printed, b"echo FOUNDSTART x\n".to_vec());
}

/// The expansion runs physical line by line, because bash expands each line it reads: a command
/// continuation line is one of them (measured), and only the line that changed is printed — the
/// line above it, unchanged, is not.
#[test]
fn a_continuation_line_is_one_of_the_lines() {
    let mut printed = Vec::new();
    let answer = expand(b"echo one\n!FOUNDSTART two", &list(), &mut printed).unwrap();
    assert_eq!(
        bytes_of(&answer.unwrap()),
        b"echo one\nFOUNDSTART x two".to_vec()
    );
    assert_eq!(printed, b"FOUNDSTART x two\n".to_vec());
}

/// The `^old^new` line form through the entry: the measured row `^a^b` with the previous event
/// `echo xax` printed `echo xbx` and ran it.
#[test]
fn the_form_line_through_the_entry() {
    let mut printed = Vec::new();
    let answer = expand(b"^a^b", &[word(c"echo xax")], &mut printed).unwrap();
    assert_eq!(bytes_of(&answer.unwrap()), b"echo xbx".to_vec());
    assert_eq!(printed, b"echo xbx\n".to_vec());
}

/// A designator that finds nothing fails the whole line — the message names it as typed, nothing
/// runs, and a line that had already changed keeps its print: bash prints the line as it reads it,
/// so an earlier line's print comes before a later line's message (measured order).
#[test]
fn a_failure_names_the_designator_and_keeps_the_print() {
    let mut printed = Vec::new();
    let err = expand(b"echo !FOUNDSTART x\n!zzq rest", &list(), &mut printed).unwrap_err();
    assert_eq!(err.current_context().to_string(), "!zzq: event not found");
    assert_eq!(printed, b"echo FOUNDSTART x x\n".to_vec());
}

fn bytes_of(text: &ShortCStr) -> Vec<u8> {
    text.as_bytes().unwrap().to_vec()
}

fn word(literal: &'static CStr) -> ShortCStr {
    ShortCStr::from(literal)
}

/// The measured shape the module doc describes: `cat <<EOF !FOUNDSTART` / `body !FOUNDSTART line`
/// / `EOF`. The **command** line carries the designator, so it expands and prints; the body line
/// below it stays exactly as typed, and the answer is the input with only the designator replaced.
/// The line split's region test decides which of the two lines may change, so the designator sits
/// on the line outside the region.
#[test]
fn the_command_line_of_a_heredoc_expands_and_the_body_stays() {
    let mut printed = Vec::new();
    let answer = expand(
        b"cat <<EOF !FOUNDSTART\nbody !FOUNDSTART line\nEOF",
        &list(),
        &mut printed,
    )
    .unwrap();
    assert_eq!(
        bytes_of(&answer.unwrap()),
        b"cat <<EOF FOUNDSTART x\nbody !FOUNDSTART line\nEOF".to_vec()
    );
    assert_eq!(printed, b"cat <<EOF FOUNDSTART x\n".to_vec());
}

/// The boundary the region test really decides: the region ends at the **start** of the delimiter
/// line (the scan's own definition — `body_regions` gives each body's span up to that start), so the
/// line that begins exactly at a region's end is the delimiter line, and a delimiter line carries a
/// designator only when the delimiter word is one — `cat <<!FOUNDSTART` with the line
/// `!FOUNDSTART` under it. Both lines expand here, so both are printed and the answer has both
/// rewritten. Measured on both shells (the delimiter then no longer matches the word, and both shells
/// report the unclosed here-doc the same way): bash prints **only** the command line — its delimiter
/// line is not expanded, and its file keeps `!FOUNDSTART` verbatim — so this boundary is a divergence,
/// and README owns it.
#[test]
fn the_line_at_a_regions_end_is_the_delimiter_line() {
    let mut printed = Vec::new();
    let answer = expand(b"cat <<!FOUNDSTART\n!FOUNDSTART", &list(), &mut printed).unwrap();
    assert_eq!(
        bytes_of(&answer.unwrap()),
        b"cat <<FOUNDSTART x\nFOUNDSTART x".to_vec()
    );
    assert_eq!(printed, b"cat <<FOUNDSTART x\nFOUNDSTART x\n".to_vec());
}

/// A direct pin on the line split: an input that ends with a newline gains no empty trailing line,
/// so the answer stays the input with only the designator replaced — the rule every measured row
/// above pins.
#[test]
fn an_input_ending_with_a_newline_gains_no_empty_line() {
    let mut printed = Vec::new();
    let answer = expand(b"!FOUNDSTART two\n", &list(), &mut printed).unwrap();
    assert_eq!(bytes_of(&answer.unwrap()), b"FOUNDSTART x two".to_vec());
    assert_eq!(printed, b"FOUNDSTART x two\n".to_vec());
}

/// The print contract over a **word** designator: a line the word designator changed is answered and
/// printed, a line with no designator on it is `None` and prints nothing. Both halves are measured
/// (task #21's rows above, and the word designators' own rows in [`designate`](crate::history::expand::designate) and
/// `tests/history.rs`); this is the two composed at the line layer, with the seed above — word 1 of
/// event 1 `FOUNDSTART x` is `x`.
#[test]
fn the_print_covers_a_word_designator_row() {
    let mut printed = Vec::new();
    assert_eq!(expand(b"echo x", &list(), &mut printed).unwrap(), None);
    assert!(printed.is_empty());

    let mut printed = Vec::new();
    let answer = expand(b"echo !1:1", &list(), &mut printed).unwrap();
    assert_eq!(bytes_of(&answer.unwrap()), b"echo x".to_vec());
    assert_eq!(printed, b"echo x\n".to_vec());
}

/// A byte the modifier chain does not know stops the designator, and its bytes are copied verbatim —
/// here the second number, which the grammar reads as a word designator only in the first slot
/// (`!1:1` is a word designator; the `:2` that follows is not one). This is the one measured answer
/// fdshell and bash do not share: bash reports its own `2: unrecognized history modifier` and runs
/// nothing, fdshell answers word 1 with the `:2` kept, and README owns the divergence. The parse is
/// [`scan`](crate::history::expand::scan)'s row; the copy is the walk's.
#[test]
fn a_byte_the_chain_does_not_know_is_copied_verbatim() {
    let mut printed = Vec::new();
    let answer = expand(b"echo !1:1:2", &list(), &mut printed).unwrap();
    assert_eq!(bytes_of(&answer.unwrap()), b"echo x:2".to_vec());
    assert_eq!(printed, b"echo x:2\n".to_vec());
}

/// The name run stops at the punctuation the word-designator grammar owns, and the tail parses from
/// there: `echo A!FOUNDSTART-b` answers the event `FOUNDSTART x` (the run stops at the dash, which
/// opens the slot), the dash answers its left side alone — word 0 — and the `b` is copied verbatim.
/// The measured row is `echo !echoT-b` printed `echo echoTb` (bash 5.3.20, 2026-12-05); this is the
/// same rule on this file's seed, so the run, the slot and the copy are one row.
#[test]
fn a_name_run_stops_at_the_punctuation_the_grammar_owns() {
    let mut printed = Vec::new();
    let answer = expand(b"echo A!FOUNDSTART-b", &list(), &mut printed).unwrap();
    assert_eq!(bytes_of(&answer.unwrap()), b"echo AFOUNDSTARTb".to_vec());
    assert_eq!(printed, b"echo AFOUNDSTARTb\n".to_vec());
}
