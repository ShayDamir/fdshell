#![allow(clippy::unwrap_used)]

use super::*;
use sys::fork_cell::ForkCell;
use sys::siginfo::WaitStatus;

fn raw(s: &str) -> ShortCStr {
    ShortCStr::from_vec(s.as_bytes().to_vec()).unwrap()
}

fn bad(value: &str) -> error_stack::Report<CmdError> {
    match parse_limit(&raw(value)) {
        Ok(limit) => panic!("expected an error for {value:?}, got {limit}"),
        Err(e) => e,
    }
}

#[test]
fn parse_limit_reads_decimal_digits() {
    assert_eq!(parse_limit(&raw("123")).unwrap(), 123);
    assert_eq!(parse_limit(&raw("0")).unwrap(), 0);
    assert_eq!(parse_limit(&raw("007")).unwrap(), 7);
}

#[test]
fn parse_limit_rejects_non_digits_and_empty() {
    for bad_value in ["12a", "", " 1", "-1"] {
        let err = bad(bad_value);
        assert!(
            matches!(
                err.current_context(),
                CmdError::CaptureLimitBad("set", _, _)
            ),
            "{bad_value:?} should report CaptureLimitBad naming `set`, got {:?}",
            err.current_context()
        );
    }
}

#[test]
fn parse_limit_rejects_overflow() {
    let err = bad("18446744073709551616");
    assert!(matches!(
        err.current_context(),
        CmdError::CaptureLimitBad("set", _, _)
    ));
}

#[test]
fn run_sets_the_limit_and_resets_the_exit_status() {
    let cell = ForkCell::new(ShellState::new());
    {
        let mut state = cell.borrow_mut().unwrap();
        state.capture_limit = 99;
        state.record_status(WaitStatus::Exited(3));
    }
    run_set_capture_limit(&raw("42"), &cell).unwrap();
    let state = cell.borrow().unwrap();
    assert_eq!(state.capture_limit, 42);
    assert_eq!(state.last_status, WaitStatus::Exited(0));
}

#[test]
fn run_rejects_a_bad_value_without_touching_state() {
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut().unwrap().capture_limit = 99;
    assert!(run_set_capture_limit(&raw("x"), &cell).is_err());
    assert_eq!(cell.borrow().unwrap().capture_limit, 99);
}
