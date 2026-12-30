#![allow(clippy::unwrap_used)]

use alloc::collections::VecDeque;
use alloc::{vec, vec::Vec};
use core::ffi::CStr;

use sys::ShortCStr;

use super::{Bound, bound, control, recall, record};
use crate::history::policy::Direction;

/// The two answers the caller passes for `HISTSIZE`: the measured default when the name is
/// unset, and "records nothing" when it answers zero.
const DEFAULT: Bound = Bound::Keep(500);
const NOTHING: Bound = Bound::RecordsNone;

/// bash 5.3.9 on this host, 2026-11-25, measured on 701 commands with both names unset on a
/// pty: unset keeps the last 500, `0` records nothing, and a parseable negative or an
/// unparseable value bounds nothing at all (all 701 survive). `+4` parses — the grammar is
/// `numarg`'s `LEGAL_NUMBER`, which accepts a sign.
#[test]
fn the_default_bounds_the_list_and_zero_records_nothing() {
    assert!(matches!(bound(None, DEFAULT, NOTHING), Bound::Keep(500)));
    assert!(matches!(
        bound(Some(&word(c"3")), DEFAULT, NOTHING),
        Bound::Keep(3)
    ));
    assert!(matches!(
        bound(Some(&word(c"0")), DEFAULT, NOTHING),
        Bound::RecordsNone
    ));
    assert!(matches!(
        bound(Some(&word(c"-1")), DEFAULT, NOTHING),
        Bound::All
    ));
    assert!(matches!(
        bound(Some(&word(c"abc")), DEFAULT, NOTHING),
        Bound::All
    ));
    assert!(matches!(
        bound(Some(&word(c"3abc")), DEFAULT, NOTHING),
        Bound::All
    ));
    assert!(matches!(
        bound(Some(&word(c"+4")), DEFAULT, NOTHING),
        Bound::Keep(4)
    ));
}

/// `HISTFILESIZE` differs from `HISTSIZE` in exactly the two places the measurement says it
/// does: an **unset** name means no cap, and a `0` truncates the file to nothing.
#[test]
fn the_two_names_differ_when_unset_and_at_zero() {
    assert!(matches!(
        bound(None, Bound::All, Bound::Keep(0)),
        Bound::All
    ));
    assert!(matches!(
        bound(Some(&word(c"0")), Bound::All, Bound::Keep(0)),
        Bound::Keep(0)
    ));
}

/// The bound drops the **oldest** end (measured: `HISTSIZE=3` with six commands leaves the
/// last three), and the same trim serves an assignment made mid-session — measured: three
/// commands, then `HISTSIZE=2`, and the file held two lines.
#[test]
fn a_bound_keeps_the_newest_end_and_an_assignment_trims_what_is_there() {
    let mut entries = VecDeque::from(words_of(&[c"one", c"two", c"three", c"four"]));
    Bound::Keep(3).trim(&mut entries);
    assert_eq!(
        bytes_of(&entries),
        vec![b"two".to_vec(), b"three".to_vec(), b"four".to_vec()]
    );
    Bound::Keep(2).trim(&mut entries);
    assert_eq!(
        bytes_of(&entries),
        vec![b"three".to_vec(), b"four".to_vec()]
    );
    Bound::All.trim(&mut entries);
    assert_eq!(
        bytes_of(&entries),
        vec![b"three".to_vec(), b"four".to_vec()]
    );
    Bound::Keep(0).trim(&mut entries);
    assert_eq!(bytes_of(&entries), Vec::<Vec<u8>>::new());
}

/// The `HISTCONTROL` table, measured: `ignoredups` and `ignorespace` are separate flags and
/// `ignoreboth` is both of them; `:` separates the words; and a word bash does not know does
/// nothing — measured `bogus`, `ignoredupe` (a synonym this build does not accept),
/// `erase-dups`, and a value with a space in it.
#[test]
fn the_table_reads_words_separated_by_colons_and_ignores_the_rest() {
    let unset = control(None);
    assert!(
        !unset.ignore_dups && !unset.ignore_space,
        "unset records everything"
    );
    let one = control(Some(&word(c"ignoredups")));
    assert!(one.ignore_dups && !one.ignore_space);
    let one = control(Some(&word(c"ignorespace")));
    assert!(!one.ignore_dups && one.ignore_space);
    let both = control(Some(&word(c"ignoreboth")));
    assert!(both.ignore_dups && both.ignore_space);
    let spelled = control(Some(&word(c"ignoredups:ignorespace")));
    assert!(spelled.ignore_dups && spelled.ignore_space);
    for unknown in [c"bogus", c"ignoredupe", c"erase-dups", c"ignoredups bogus"] {
        let inert = control(Some(&word(unknown)));
        assert!(
            !inert.ignore_dups && !inert.ignore_space,
            "{unknown:?} is not a word"
        );
    }
}

/// The dedup **default**, which the task refuses to guess: with `HISTCONTROL` unset,
/// duplicates are recorded like everything else (measured).
#[test]
fn duplicates_are_recorded_by_default() {
    assert!(record(
        &control(None),
        &VecDeque::from(words_of(&[c"echo a"])),
        &word(c"echo a")
    ));
}

/// `ignoredups` skips a line equal to the entry **immediately before it** — measured: `a`,
/// `b`, `a` all stay, and only a second `a` straight after an `a` is dropped.
#[test]
fn ignoredups_skips_only_a_line_equal_to_the_one_before_it() {
    let table = control(Some(&word(c"ignoredups")));
    assert!(!record(
        &table,
        &VecDeque::from(words_of(&[c"a"])),
        &word(c"a")
    ));
    assert!(record(
        &table,
        &VecDeque::from(words_of(&[c"a", c"b"])),
        &word(c"a")
    ));
    assert!(record(
        &table,
        &VecDeque::from(words_of(&[c"a"])),
        &word(c"b")
    ));
}

/// `ignorespace` skips a line that **starts** with a space (measured); a line that merely
/// contains one is recorded, and so is an empty line.
#[test]
fn ignorespace_skips_a_line_that_starts_with_a_space() {
    let table = control(Some(&word(c"ignorespace")));
    assert!(!record(&table, &VecDeque::new(), &word(c" ls")));
    assert!(record(&table, &VecDeque::new(), &word(c"a b")));
    assert!(record(&table, &VecDeque::new(), &word(c"")));
    let dups_only = control(Some(&word(c"ignoredups")));
    assert!(record(&dups_only, &VecDeque::new(), &word(c" ls")));
}

/// The recall walk, measured on a pty: from the bottom (the walk has not started, so
/// `position` is `None`) `Up` answers the newest entry, and the cursor lands at its end —
/// the buffer half of that is pinned in `repl::line::editor::tests`.
#[test]
fn up_from_the_bottom_is_the_newest_entry() {
    let entries = words_of(&[c"first", c"second", c"third"]);
    assert_eq!(
        recall(&entries, None, Direction::Up, b"").as_deref(),
        Some(b"third".as_slice())
    );
}

/// Each further `Up` is the entry before that; past the top the key does nothing (measured:
/// the walk stops at the oldest entry without touching the buffer).
#[test]
fn each_up_is_the_entry_before_it_and_past_the_top_the_key_does_nothing() {
    let entries = words_of(&[c"first", c"second", c"third"]);
    assert_eq!(
        recall(&entries, Some(2), Direction::Up, b"typed").as_deref(),
        Some(b"second".as_slice())
    );
    assert_eq!(
        recall(&entries, Some(1), Direction::Up, b"typed").as_deref(),
        Some(b"first".as_slice())
    );
    assert_eq!(recall(&entries, Some(0), Direction::Up, b"typed"), None);
}

/// `Down` walks back, and the bottom slot answers **the line that was there before the first
/// `Up`** — including an empty one (measured both). A `Down` from the bottom does nothing,
/// and an empty list answers nothing to any key.
#[test]
fn down_walks_back_to_the_bottom_slot_and_past_it_does_nothing() {
    let entries = words_of(&[c"first", c"second"]);
    assert_eq!(
        recall(&entries, Some(0), Direction::Down, b"typed").as_deref(),
        Some(b"second".as_slice())
    );
    assert_eq!(
        recall(&entries, Some(1), Direction::Down, b"typed").as_deref(),
        Some(b"typed".as_slice())
    );
    assert_eq!(recall(&entries, None, Direction::Down, b"typed"), None);
    assert_eq!(
        recall(&entries, Some(1), Direction::Down, b"").as_deref(),
        Some(b"".as_slice())
    );
    assert_eq!(recall(&[], None, Direction::Up, b"typed"), None);
}

fn word(literal: &'static CStr) -> ShortCStr {
    ShortCStr::from(literal)
}

fn words_of(words: &[&'static CStr]) -> Vec<ShortCStr> {
    words.iter().map(|word| ShortCStr::from(*word)).collect()
}

fn bytes_of(entries: &VecDeque<ShortCStr>) -> Vec<Vec<u8>> {
    entries
        .iter()
        .map(|entry| entry.as_bytes().unwrap().to_vec())
        .collect()
}
