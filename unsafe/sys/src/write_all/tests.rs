#![allow(clippy::unwrap_used)]

use super::write_all_with;
use crate::SyscallError;
use alloc::vec;
use alloc::vec::Vec;

fn eintr() -> SyscallError {
    SyscallError::Other {
        errno: libc::EINTR,
        syscall: "write",
    }
}

/// Run `write_all_with` over a scripted `write`: each call records the
/// slice it was handed and answers the next scripted outcome (a full
/// write once the script is exhausted).
fn run(
    outcomes: Vec<Result<usize, SyscallError>>,
    buf: &[u8],
) -> (Result<(), SyscallError>, Vec<Vec<u8>>) {
    let mut idx = 0usize;
    let mut calls = Vec::new();
    let mut write = |b: &[u8]| {
        calls.push(b.to_vec());
        let outcome = outcomes.get(idx).cloned().unwrap_or(Ok(b.len()));
        idx += 1;
        outcome
    };
    (write_all_with(&mut write, buf), calls)
}

#[test]
fn zero_write_on_non_empty_is_error() {
    let (result, calls) = run(vec![Ok(0)], b"hello");
    assert_eq!(result, Err(SyscallError::ZeroWrite));
    assert_eq!(calls, vec![b"hello".to_vec()]);
}

#[test]
fn zero_write_after_partial_is_error() {
    let (result, calls) = run(vec![Ok(2), Ok(0)], b"hello");
    assert_eq!(result, Err(SyscallError::ZeroWrite));
    assert_eq!(calls, vec![b"hello".to_vec(), b"llo".to_vec()]);
}

#[test]
fn eintr_retries_then_full_write() {
    let (result, calls) = run(vec![Err(eintr()), Err(eintr()), Ok(5)], b"hello");
    assert_eq!(result, Ok(()));
    assert_eq!(calls, vec![b"hello".to_vec(); 3]);
}

#[test]
fn partial_then_eintr_then_rest() {
    let (result, calls) = run(vec![Ok(2), Err(eintr()), Ok(3)], b"hello");
    assert_eq!(result, Ok(()));
    assert_eq!(
        calls,
        vec![b"hello".to_vec(), b"llo".to_vec(), b"llo".to_vec()]
    );
}

#[test]
fn empty_buffer_is_noop() {
    let (result, calls) = run(vec![], b"");
    assert_eq!(result, Ok(()));
    assert!(calls.is_empty());
}

#[test]
fn non_eintr_error_propagates_without_retry() {
    let (result, calls) = run(vec![Err(SyscallError::EAGAIN("write"))], b"hello");
    assert_eq!(result, Err(SyscallError::EAGAIN("write")));
    assert_eq!(calls, vec![b"hello".to_vec()]);
}

#[test]
fn over_count_is_never() {
    let (result, calls) = run(vec![Ok(6)], b"hello");
    assert_eq!(result, Err(SyscallError::Never));
    assert_eq!(calls, vec![b"hello".to_vec()]);
}
