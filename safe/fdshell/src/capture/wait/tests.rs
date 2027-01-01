#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
use std::sync::atomic::{AtomicUsize, Ordering};

use super::{deadline, remaining_ms, wait_for_more, wait_with_poll};
use crate::error::capture::CaptureError;
use sys::SyscallError;
use sys::net::socketpair;

fn now_us() -> u64 {
    sys::clock::monotonic_us().unwrap()
}

#[test]
fn deadline_is_the_grace_from_now() {
    let before = now_us();
    let at = deadline(100_000).unwrap();
    assert!(at >= before + 100_000);
    assert!(at < before + 200_000);
}

#[test]
fn remaining_ms_clamps_at_zero_and_counts_down() {
    assert_eq!(remaining_ms(now_us()).unwrap(), 0);
    let left = remaining_ms(now_us() + 100_000).unwrap();
    assert!((90..=100).contains(&left), "remaining was {left}");
}

#[test]
fn wait_for_more_answers_ready_when_data_is_already_queued() {
    let (sender, receiver) = socketpair().expect("socketpair");
    sender.write(b"x").expect("write");
    assert!(wait_for_more(&receiver, deadline(100_000).unwrap()).unwrap());
    drop(sender);
}

#[test]
fn wait_for_more_answers_false_on_expiry_with_no_data() {
    let (_sender, receiver) = socketpair().expect("socketpair");
    let start = now_us();
    assert!(!wait_for_more(&receiver, deadline(20_000).unwrap()).unwrap());
    assert!(now_us() - start >= 15_000, "expiry waited for the deadline");
}

static POLL_CALLS: AtomicUsize = AtomicUsize::new(0);

fn eintr_then_ready(_fds: &mut [sys::poll::PollFd], _ms: i32) -> Result<usize, SyscallError> {
    if POLL_CALLS.fetch_add(1, Ordering::SeqCst) == 0 {
        Err(SyscallError::Other {
            errno: sys::errno::EINTR,
            syscall: "poll",
        })
    } else {
        Ok(1)
    }
}

#[test]
fn wait_with_poll_retries_eintr_with_the_time_left() {
    let (_sender, receiver) = socketpair().expect("socketpair");
    POLL_CALLS.store(0, Ordering::SeqCst);
    assert!(wait_with_poll(&receiver, deadline(100_000).unwrap(), eintr_then_ready).unwrap());
    assert_eq!(POLL_CALLS.load(Ordering::SeqCst), 2);
}

fn always_badf(_fds: &mut [sys::poll::PollFd], _ms: i32) -> Result<usize, SyscallError> {
    Err(SyscallError::Other {
        errno: sys::errno::EBADF,
        syscall: "poll",
    })
}

#[test]
fn wait_with_poll_reports_a_poll_error_as_receive_failed() {
    let (_sender, receiver) = socketpair().expect("socketpair");
    let result = wait_with_poll(&receiver, deadline(100_000).unwrap(), always_badf);
    match result {
        Err(e) if matches!(e.current_context(), CaptureError::ReceiveFailed) => {}
        _other => panic!("expected ReceiveFailed"),
    }
}
