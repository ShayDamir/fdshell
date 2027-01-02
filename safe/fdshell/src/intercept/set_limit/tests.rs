#![allow(clippy::unwrap_used)]

use super::*;
use sys::fork_cell::ForkCell;
use sys::siginfo::WaitStatus;

fn raw(s: &str) -> ShortCStr {
    ShortCStr::from_vec(s.as_bytes().to_vec()).unwrap()
}

fn bad(value: &str) -> error_stack::Report<CmdError> {
    match parse_decimal(&raw(value), CAPTURE_FLAG, CmdError::CaptureLimitBad) {
        Ok(limit) => panic!("expected an error for {value:?}, got {limit}"),
        Err(e) => e,
    }
}

#[test]
fn parse_decimal_reads_decimal_digits() {
    let parse = |value: &str| parse_decimal(&raw(value), CAPTURE_FLAG, CmdError::CaptureLimitBad);
    assert_eq!(parse("123").unwrap(), 123);
    assert_eq!(parse("0").unwrap(), 0);
    assert_eq!(parse("007").unwrap(), 7);
}

#[test]
fn parse_decimal_rejects_non_digits_and_empty() {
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
fn parse_decimal_rejects_overflow() {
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

#[test]
fn run_set_job_limit_sets_the_cap_and_resets_the_exit_status() {
    let cell = ForkCell::new(ShellState::new());
    {
        let mut state = cell.borrow_mut().unwrap();
        state.record_status(WaitStatus::Exited(3));
    }
    run_set_job_limit(&raw("42"), &cell).unwrap();
    let state = cell.borrow().unwrap();
    assert_eq!(state.max_jobs, 42);
    assert_eq!(state.last_status, WaitStatus::Exited(0));
}

#[test]
fn run_set_job_limit_accepts_zero() {
    let cell = ForkCell::new(ShellState::new());
    run_set_job_limit(&raw("0"), &cell).unwrap();
    assert_eq!(cell.borrow().unwrap().max_jobs, 0);
}

#[test]
fn run_set_job_limit_rejects_a_bad_value_without_touching_state() {
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut().unwrap().max_jobs = 7;
    for bad_value in ["x", "12a", "18446744073709551616"] {
        let err = run_set_job_limit(&raw(bad_value), &cell).unwrap_err();
        assert!(
            matches!(
                err.current_context(),
                CmdError::JobLimitBad("set", JOBS_FLAG, _)
            ),
            "{bad_value:?} should report JobLimitBad, got {:?}",
            err.current_context()
        );
    }
    assert_eq!(cell.borrow().unwrap().max_jobs, 7);
}

#[test]
fn bare_job_limit_query_keeps_the_cap_and_answers_rc_0() {
    let cell = ForkCell::new(ShellState::new());
    {
        let mut state = cell.borrow_mut().unwrap();
        state.record_status(WaitStatus::Exited(3));
    }
    run_set_job_limit(&raw(""), &cell).unwrap();
    let state = cell.borrow().unwrap();
    assert_eq!(state.max_jobs, crate::state::jobs::MAX_JOBS);
    assert_eq!(state.last_status, WaitStatus::Exited(0));
}
