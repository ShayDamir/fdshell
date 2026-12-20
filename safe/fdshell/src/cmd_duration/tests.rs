#![allow(clippy::unwrap_used)]

//! The rule table of [`super`], row by row, in-process — the `winsize.rs`/`random.rs`
//! shape: the clock runs at the wrapper's two sites, and every decision it feeds is a
//! parameter here. The rows that need a real prompt session (the first prompt, the hook,
//! a blank line, a signal) are `safe/fdshell/tests/cmd_duration.rs`.

use super::*;
use alloc::string::String;

use sys::ShortCStr;

fn name() -> ShortCStr {
    c"CMD_DURATION".into()
}

fn stored_row(state: &ShellState) -> Option<String> {
    state
        .strings
        .get(&name())
        .map(|v| String::from_utf8_lossy(v.value.as_bytes().unwrap()).into_owned())
}

fn exported_row(state: &ShellState) -> Option<String> {
    state
        .exports
        .get(&name())
        .and_then(Option::as_ref)
        .map(|v| String::from_utf8_lossy(v.value.as_bytes().unwrap()).into_owned())
}

fn cell() -> ForkCell<ShellState> {
    ForkCell::new(ShellState::new())
}

/// Both stamps, or nothing: a number answers only from a pair, and either missing stamp
/// writes nothing (the clock-failure rule is data, not a comment).
#[test]
fn both_stamps_or_nothing() {
    assert_eq!(written(Some(0), Some(1999)), Some(1));
    assert_eq!(written(None, Some(1999)), None);
    assert_eq!(written(Some(0), None), None);
    assert_eq!(written(None, None), None);
}

/// The direction and the truncation, pinned as data (LESSONS: "saturating_sub hides an inverted time delta as a silent zero"): `end - start` on both sides of the
/// millisecond boundary — `(0, 1999)` lands on `1` and `(0, 999)` on `0` (a sub-ms span
/// answers `0`). The pair with a moving start is what separates the subtraction from an
/// addition, which the zero-start rows cannot tell apart.
#[test]
fn the_span_is_end_minus_start() {
    assert_eq!(written(Some(0), Some(1999)), Some(1));
    assert_eq!(written(Some(0), Some(999)), Some(0));
    assert_eq!(written(Some(1000), Some(2999)), Some(1));
    assert_eq!(written(Some(1000), Some(1999)), Some(0));
    assert_eq!(written(Some(0), Some(0)), Some(0));
}

/// The render is the plain decimal the `--cmd-duration=` flag consumes: no leading
/// zeros, no sign, no unit — exact bytes, because the format is the decision's output
/// shape. The zero row is the sub-millisecond answer no window row can pin.
#[test]
fn the_answer_is_a_plain_decimal() {
    let mut state = ShellState::new();
    write_ms(&mut state, 0);
    assert_eq!(stored_row(&state).as_deref(), Some("0"));
    write_ms(&mut state, 1);
    assert_eq!(stored_row(&state).as_deref(), Some("1"));
    write_ms(&mut state, 750);
    assert_eq!(stored_row(&state).as_deref(), Some("750"));
    write_ms(&mut state, 4_999_999);
    assert_eq!(stored_row(&state).as_deref(), Some("4999999"));
}

/// The store row and nothing else: the name reaches `set`-style listings through the
/// store, and the export map stays empty, so `export -p` lists nothing and a child's
/// environment has no row (the `PIPESTATUS` precedent).
#[test]
fn the_write_lands_in_the_store_not_the_export() {
    let mut state = ShellState::new();
    write_ms(&mut state, 42);
    assert_eq!(stored_row(&state).as_deref(), Some("42"));
    assert_eq!(exported_row(&state), None);
}

/// The record takes stamps and nothing else: the window writes on a clean run and on a
/// reported one — a signal death answers the span exactly like a clean exit, because the
/// decision never looks at how the run ended. And the run's own report is never swallowed
/// by the window: it comes back from [`timed`] with its identity.
#[test]
fn the_answer_does_not_care_how_the_run_ended() {
    let clean = cell();
    timed(&clean, || Ok(())).unwrap();
    let clean = clean.borrow().unwrap();
    assert!(stored_row(&clean).is_some(), "a clean run records");
    drop(clean);

    let reported = cell();
    let err = timed(&reported, || Err(Report::new(CmdError::Invalid)))
        .err()
        .unwrap();
    assert!(
        matches!(err.current_context(), CmdError::Invalid),
        "the run's own report survives the window"
    );
    let reported = reported.borrow().unwrap();
    assert!(stored_row(&reported).is_some(), "a reported run records");
}
