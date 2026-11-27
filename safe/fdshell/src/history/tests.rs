#![allow(clippy::unwrap_used)]

use alloc::{format, vec, vec::Vec};

use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::state::ShellState;

use super::{record, snapshot};

/// The contract story #21 relies on, measured: one entry per submitted input, in submission
/// order, index 0 the oldest, and every entry **verbatim** — including a `!!` and a `*`, which
/// this layer stores as the characters that were typed (`histexpand` is out of this task).
#[test]
fn the_list_keeps_everything_verbatim_in_submission_order() {
    let cell = fresh();
    for line in ["echo one", "echo !!", "echo *"] {
        record(&cell, &input(line));
    }
    assert_eq!(
        bytes_of(&snapshot(&cell)),
        vec![
            b"echo one".to_vec(),
            b"echo !!".to_vec(),
            b"echo *".to_vec()
        ]
    );
}

/// The `HISTSIZE` bound through the shell path, at its measured default and at tiny values:
/// it keeps the newest end — 701 commands under the default came back as the last 500, and
/// `HISTSIZE=3` with five commands left the last three.
#[test]
fn the_default_bound_keeps_the_newest_end() {
    let cell = fresh();
    for n in 1..=501 {
        record(&cell, &input(format!("echo {n}").as_str()));
    }
    let kept = bytes_of(&snapshot(&cell));
    assert_eq!(kept.len(), 500, "the compiled default, measured");
    assert_eq!(kept.first().unwrap(), b"echo 2");
    assert_eq!(kept.last().unwrap(), b"echo 501");
    assign(&cell, c"HISTSIZE", c"3");
    assert_eq!(
        bytes_of(&snapshot(&cell)),
        vec![
            b"echo 499".to_vec(),
            b"echo 500".to_vec(),
            b"echo 501".to_vec()
        ]
    );
}

/// `HISTSIZE=0` records **nothing** at all (measured), and a negative or unparseable value
/// bounds nothing — all seven hundred and one commands survive.
#[test]
fn zero_records_nothing_and_a_bad_number_bounds_nothing() {
    let cell = fresh();
    assign(&cell, c"HISTSIZE", c"0");
    record(&cell, &input("echo a"));
    record(&cell, &input("echo b"));
    assert!(snapshot(&cell).is_empty());
    assign(&cell, c"HISTSIZE", c"-1");
    for n in 1..=701 {
        record(&cell, &input(format!("echo {n}").as_str()));
    }
    assert_eq!(snapshot(&cell).len(), 701, "no bound at all");
    assign(&cell, c"HISTSIZE", c"abc");
    assert_eq!(snapshot(&cell).len(), 701);
}

/// The dedup **default** through the shell path (measured: duplicates are recorded), and
/// `ignoredups` skipping only a line equal to the entry straight before it — `a`, `b`, `a` all
/// stay.
#[test]
fn duplicates_are_recorded_by_default_and_ignoredups_skips_the_adjacent_pair() {
    let cell = fresh();
    for line in ["a", "b", "a", "a"] {
        record(&cell, &input(line));
    }
    assert_eq!(
        bytes_of(&snapshot(&cell)),
        vec![b"a".to_vec(), b"b".to_vec(), b"a".to_vec(), b"a".to_vec()]
    );
    let cell = fresh();
    assign(&cell, c"HISTCONTROL", c"ignoredups");
    for line in ["a", "b", "a", "a"] {
        record(&cell, &input(line));
    }
    assert_eq!(
        bytes_of(&snapshot(&cell)),
        vec![b"a".to_vec(), b"b".to_vec(), b"a".to_vec()]
    );
}

/// `ignorespace` skips a line that starts with a space, and `ignoreboth` is both flags at
/// once (measured). At this layer the rule sees the line as the caller handed it over; the
/// REPL hands over the **trimmed** input, which is the divergence README owns (a leading space
/// never reaches the list on the interactive path).
#[test]
fn ignorespace_and_ignoreboth_are_the_two_flags_the_table_lists() {
    let cell = fresh();
    assign(&cell, c"HISTCONTROL", c"ignorespace");
    record(&cell, &input(" ls"));
    record(&cell, &input("ls"));
    assert_eq!(bytes_of(&snapshot(&cell)), vec![b"ls".to_vec()]);
    assign(&cell, c"HISTCONTROL", c"ignoreboth");
    record(&cell, &input(" ls"));
    record(&cell, &input(" ls"));
    record(&cell, &input("ignored"));
    assert_eq!(
        bytes_of(&snapshot(&cell)),
        vec![b"ls".to_vec(), b"ignored".to_vec()]
    );
}

/// The list has **one owner**, the `ShellState` field, and the editor is handed a snapshot:
/// an earlier snapshot is untouched by what the list collects afterwards (the LESSONS recipe
/// that keeps the editor's rows in-process).
#[test]
fn the_snapshot_is_data_not_a_borrow() {
    let cell = fresh();
    record(&cell, &input("echo one"));
    let before = snapshot(&cell);
    record(&cell, &input("echo two"));
    assert_eq!(bytes_of(&before), vec![b"echo one".to_vec()]);
    assert_eq!(
        bytes_of(&snapshot(&cell)),
        vec![b"echo one".to_vec(), b"echo two".to_vec()]
    );
}

/// The setter's `HISTSIZE` sync (measured): an assignment **trims the list that is already
/// there** — three commands, then `HISTSIZE=2`, left two lines — and the append boundary
/// counts the entries that survive the trim, since a bound records what it records.
#[test]
fn an_assignment_trims_the_list_that_is_already_there() {
    let cell = fresh();
    for line in ["one", "two", "three"] {
        record(&cell, &input(line));
    }
    assign(&cell, c"HISTSIZE", c"2");
    assert_eq!(
        bytes_of(&snapshot(&cell)),
        vec![b"two".to_vec(), b"three".to_vec()]
    );
    // The boundary as the append path would have it: the first two entries came from the
    // startup read, the third is this session's.
    cell.borrow_mut().unwrap().history_read = 2;
    assign(&cell, c"HISTSIZE", c"1");
    assert_eq!(bytes_of(&snapshot(&cell)), vec![b"three".to_vec()]);
    assert_eq!(
        cell.borrow().unwrap().history_read,
        1,
        "one of the read's two entries went out with the trim, so one survives"
    );
}

/// The same boundary rule on the **record** path (the row above pins only the setter's
/// sync): a list already at its bound, the read's count set to what the startup read put
/// in, and a `record` that **trims**. One of the read's entries goes out with the trim, so
/// the boundary moves down by exactly one; a spelling that keeps `before` at the pre-append
/// length leaves it where it was.
#[test]
fn a_record_that_trims_moves_the_boundary_by_the_entry_it_dropped() {
    let cell = fresh();
    assign(&cell, c"HISTSIZE", c"2");
    for line in ["one", "two"] {
        record(&cell, &input(line));
    }
    cell.borrow_mut().unwrap().history_read = 2;
    record(&cell, &input("three"));
    assert_eq!(
        bytes_of(&snapshot(&cell)),
        vec![b"two".to_vec(), b"three".to_vec()]
    );
    assert_eq!(
        cell.borrow().unwrap().history_read,
        1,
        "the trim dropped one of the read's two entries, so one survives"
    );
}

/// An **interactive** state: the module records only for a shell whose stdin is a terminal
/// (measured, bash records nothing for a piped run), so the rows below have to look like one.
fn fresh() -> ForkCell<ShellState> {
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut().unwrap().interactive = true;
    cell
}

fn assign(
    cell: &ForkCell<ShellState>,
    name: &'static core::ffi::CStr,
    value: &'static core::ffi::CStr,
) {
    let mut state = cell.borrow_mut().unwrap();
    state.set_var(
        ShortCStr::from(name),
        sys::ImportedStr::shell(ShortCStr::from(value)),
    );
}

/// One submitted input, as the REPL hands it over: the trimmed line, with the position and
/// origin the read stamps on it (the record point sees this type).
fn input(text: &str) -> sys::ScriptText {
    sys::ScriptText::new(
        ShortCStr::from_vec(text.as_bytes().to_vec()).unwrap(),
        sys::Position::new(1, 1),
        sys::Origin::Stdin,
    )
}

fn bytes_of(list: &[ShortCStr]) -> Vec<Vec<u8>> {
    list.iter()
        .map(|entry| entry.as_bytes().unwrap().to_vec())
        .collect()
}

/// The gate the measurement decided: a run whose stdin is a pipe records nothing and — with
/// nothing read from a `HISTFILE` either — writes nothing (measured against bash, which
/// records and writes nothing for a piped script; `tests/history.rs` pins the same from the
/// outside).
#[test]
fn a_non_interactive_run_records_nothing() {
    let cell = ForkCell::new(ShellState::new());
    record(&cell, &input("echo one"));
    record(&cell, &input("echo two"));
    assert!(snapshot(&cell).is_empty(), "the REPL runs on a pipe too");
}
