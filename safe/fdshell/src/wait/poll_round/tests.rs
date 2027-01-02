#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::sync::atomic::{AtomicI32, AtomicUsize, Ordering};

use super::{poll_round, poll_with_retry};
use crate::error::wait::WaitError;
use crate::wait::round::{PollEntry, ReleaseKey};
use sys::SyscallError;
use sys::poll::PollFd;

static CALLS: AtomicUsize = AtomicUsize::new(0);
static FIRST_MS: AtomicI32 = AtomicI32::new(0);
static SECOND_MS: AtomicI32 = AtomicI32::new(0);
static LAST_MS: AtomicI32 = AtomicI32::new(0);

fn eintr() -> SyscallError {
    SyscallError::Other {
        errno: sys::errno::EINTR,
        syscall: "poll",
    }
}

fn reset() {
    CALLS.store(0, Ordering::SeqCst);
    FIRST_MS.store(0, Ordering::SeqCst);
    SECOND_MS.store(0, Ordering::SeqCst);
    LAST_MS.store(0, Ordering::SeqCst);
}

fn entry(raw: i32) -> PollEntry {
    PollEntry {
        raw,
        events: sys::poll::POLLIN,
        revents: 0,
        ready_mask: sys::poll::POLLIN,
        arm: 0,
        release: ReleaseKey::None,
        finished: false,
        reap: false,
    }
}

fn eintr_then_ready(fds: &mut [PollFd], _ms: i32) -> Result<usize, SyscallError> {
    if CALLS.fetch_add(1, Ordering::SeqCst) == 0 {
        Err(eintr())
    } else {
        fds[0].revents = sys::poll::POLLIN;
        Ok(1)
    }
}

#[test]
fn eintr_then_ready_retries_and_reports_ready() {
    reset();
    let mut fds = [PollFd::new(3, sys::poll::POLLIN)];
    assert_eq!(
        poll_with_retry(&mut fds, 1000, eintr_then_ready).unwrap(),
        1
    );
    assert_eq!(CALLS.load(Ordering::SeqCst), 2);
    assert_eq!(fds[0].revents, sys::poll::POLLIN);
}

fn eintr_burns_time_then_times_out(_fds: &mut [PollFd], ms: i32) -> Result<usize, SyscallError> {
    match CALLS.fetch_add(1, Ordering::SeqCst) {
        0 => {
            FIRST_MS.store(ms, Ordering::SeqCst);
            std::thread::sleep(std::time::Duration::from_millis(30));
            Err(eintr())
        }
        _ => {
            SECOND_MS.store(ms, Ordering::SeqCst);
            Ok(0)
        }
    }
}

#[test]
fn finite_retry_recomputes_the_remaining_time() {
    reset();
    let mut fds = [PollFd::new(3, sys::poll::POLLIN)];
    assert_eq!(
        poll_with_retry(&mut fds, 200, eintr_burns_time_then_times_out).unwrap(),
        0
    );
    assert_eq!(CALLS.load(Ordering::SeqCst), 2);
    let first = FIRST_MS.load(Ordering::SeqCst);
    let second = SECOND_MS.load(Ordering::SeqCst);
    assert!(first > 0 && first <= 200, "first timeout was {first}");
    assert!(second < first, "retry did not shrink: {first} -> {second}");
}

fn always_badf(_fds: &mut [PollFd], _ms: i32) -> Result<usize, SyscallError> {
    Err(SyscallError::Other {
        errno: sys::errno::EBADF,
        syscall: "poll",
    })
}

#[test]
fn a_non_eintr_error_propagates_as_poll() {
    let mut fds = [PollFd::new(3, sys::poll::POLLIN)];
    let result = poll_with_retry(&mut fds, 1000, always_badf);
    match result {
        Err(e) if matches!(*e.current_context(), WaitError::Poll) => {}
        _other => panic!("expected WaitError::Poll"),
    }
}

fn eintr_then_ready_recording(fds: &mut [PollFd], ms: i32) -> Result<usize, SyscallError> {
    match CALLS.fetch_add(1, Ordering::SeqCst) {
        0 => {
            FIRST_MS.store(ms, Ordering::SeqCst);
            Err(eintr())
        }
        _ => {
            SECOND_MS.store(ms, Ordering::SeqCst);
            fds[0].revents = sys::poll::POLLIN;
            Ok(1)
        }
    }
}

#[test]
fn infinite_retry_stays_at_minus_one() {
    reset();
    let mut fds = [PollFd::new(3, sys::poll::POLLIN)];
    assert_eq!(
        poll_with_retry(&mut fds, -1, eintr_then_ready_recording).unwrap(),
        1
    );
    assert_eq!(FIRST_MS.load(Ordering::SeqCst), -1);
    assert_eq!(SECOND_MS.load(Ordering::SeqCst), -1);
}

fn eintr_until_zero(_fds: &mut [PollFd], ms: i32) -> Result<usize, SyscallError> {
    CALLS.fetch_add(1, Ordering::SeqCst);
    LAST_MS.store(ms, Ordering::SeqCst);
    if ms == 0 { Ok(0) } else { Err(eintr()) }
}

#[test]
fn always_eintr_terminates_at_the_deadline() {
    reset();
    let mut fds = [PollFd::new(3, sys::poll::POLLIN)];
    assert_eq!(poll_with_retry(&mut fds, 5, eintr_until_zero).unwrap(), 0);
    assert!(CALLS.load(Ordering::SeqCst) >= 2, "no retry happened");
    assert_eq!(LAST_MS.load(Ordering::SeqCst), 0);
}

#[test]
fn poll_round_reports_ready_and_copies_revents() {
    let (rd, wr) = sys::pipe::pipe2(0).unwrap();
    wr.write(b"hi\n").unwrap();
    let mut entries = [entry(rd.as_raw())];
    assert_eq!(poll_round(&mut entries, 1000).unwrap(), 1);
    assert!(entries[0].revents & sys::poll::POLLIN != 0);
}

#[test]
fn poll_round_times_out_with_zero() {
    let (rd, _wr) = sys::pipe::pipe2(0).unwrap();
    let mut entries = [entry(rd.as_raw())];
    assert_eq!(poll_round(&mut entries, 0).unwrap(), 0);
    assert_eq!(entries[0].revents, 0);
}
