#![allow(clippy::unwrap_used)]

use alloc::vec;
use alloc::vec::Vec;

use error_stack::Report;
use sys::SyscallError;

use crate::error::BuiltinError;

use super::transfer;

fn eintr() -> SyscallError {
    SyscallError::Other {
        errno: sys::errno::EINTR,
        syscall: "splice",
    }
}

/// Run `transfer` over a scripted `step`: each call records the `want`
/// it was handed and answers the next scripted outcome (`Ok(0)` once
/// the script is exhausted).
fn run(
    outcomes: Vec<Result<usize, SyscallError>>,
    count: Option<u64>,
) -> (Result<usize, Report<BuiltinError>>, Vec<usize>) {
    let mut idx = 0usize;
    let mut wants = Vec::new();
    let mut step = |want: usize| {
        wants.push(want);
        let outcome = outcomes.get(idx).cloned().unwrap_or(Ok(0));
        idx += 1;
        outcome
    };
    (transfer(count, &mut step), wants)
}

#[test]
fn eintr_retries_then_completes() {
    let (result, wants) = run(vec![Err(eintr()), Err(eintr()), Ok(3), Ok(0)], Some(10));
    assert_eq!(result.unwrap(), 3);
    // The same request is re-issued after each EINTR.
    assert_eq!(wants, vec![10, 10, 10, 7]);
}

#[test]
fn eintr_after_partial_keeps_moved_bytes() {
    let (result, wants) = run(vec![Ok(2), Err(eintr()), Ok(2)], Some(4));
    assert_eq!(result.unwrap(), 4);
    // The second request is for the remaining 2 bytes.
    assert_eq!(wants, vec![4, 2, 2]);
}

#[test]
fn eagain_breaks_with_moved_so_far() {
    let (result, wants) = run(vec![Ok(2), Err(SyscallError::EAGAIN("splice"))], None);
    assert_eq!(result.unwrap(), 2);
    assert_eq!(wants.len(), 2);
}

#[test]
fn count_caps_requests_at_chunk() {
    let (result, wants) = run(
        vec![Ok(65_536), Ok(65_536), Ok(65_536), Ok(3_392)],
        Some(200_000),
    );
    assert_eq!(result.unwrap(), 200_000);
    assert_eq!(wants, vec![65_536, 65_536, 65_536, 3_392]);
}

#[test]
fn unbounded_requests_chunk_each_time() {
    let (result, wants) = run(vec![Ok(5), Ok(0)], None);
    assert_eq!(result.unwrap(), 5);
    assert_eq!(wants, vec![65_536, 65_536]);
}

#[test]
fn other_error_propagates_with_syscall_context() {
    let (result, _wants) = run(vec![Err(SyscallError::EINVAL("sendfile"))], Some(10));
    assert!(matches!(
        result.unwrap_err().current_context(),
        BuiltinError::Syscall
    ));
}

#[test]
fn zero_count_makes_no_request() {
    let (result, wants) = run(vec![], Some(0));
    assert_eq!(result.unwrap(), 0);
    assert!(wants.is_empty());
}
