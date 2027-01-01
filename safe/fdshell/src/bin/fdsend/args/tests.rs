#![allow(clippy::unwrap_used)]

use alloc::vec::Vec;
use sys::ShortCStr;

use super::parse_args;
use crate::error::FdsendError;

fn words(parts: &[&[u8]]) -> Vec<ShortCStr> {
    parts
        .iter()
        .map(|p| ShortCStr::from_slice(p).unwrap())
        .collect()
}

fn context_of(result: &error_stack::Report<FdsendError>) -> &FdsendError {
    result.current_context()
}

#[test]
fn no_arguments_is_missing_tag() {
    let err = parse_args(&[]).unwrap_err();
    assert!(matches!(context_of(&err), FdsendError::MissingTag));
}

#[test]
fn tag_only_is_missing_fd() {
    let err = parse_args(&words(&[b"m"])).unwrap_err();
    assert!(matches!(context_of(&err), FdsendError::MissingFd));
}

#[test]
fn tag_and_fds_keep_argv_order() {
    let (tag, fds) = parse_args(&words(&[b"m", b"3", b"4"])).unwrap();
    assert_eq!(tag.as_bytes().unwrap(), b"m");
    assert_eq!(fds, alloc::vec![3, 4]);
}

#[test]
fn single_fd_parses() {
    let (tag, fds) = parse_args(&words(&[b"tag", b"7"])).unwrap();
    assert_eq!(tag.as_bytes().unwrap(), b"tag");
    assert_eq!(fds, alloc::vec![7]);
}

#[test]
fn tag_with_equals_and_percent_is_verbatim() {
    let (tag, fds) = parse_args(&words(&[b"a=b%c", b"3"])).unwrap();
    assert_eq!(tag.as_bytes().unwrap(), b"a=b%c");
    assert_eq!(fds, alloc::vec![3]);
}

#[test]
fn non_decimal_fd_is_invalid() {
    let err = parse_args(&words(&[b"m", b"x"])).unwrap_err();
    assert!(matches!(context_of(&err), FdsendError::InvalidFd));
}

#[test]
fn empty_fd_is_invalid() {
    let err = parse_args(&words(&[b"m", b""])).unwrap_err();
    assert!(matches!(context_of(&err), FdsendError::InvalidFd));
}

#[test]
fn negative_fd_is_invalid() {
    let err = parse_args(&words(&[b"m", b"-1"])).unwrap_err();
    assert!(matches!(context_of(&err), FdsendError::InvalidFd));
}

#[test]
fn ready_alone_parses_to_empty_fds() {
    let (tag, fds) = parse_args(&words(&[b"ready"])).unwrap();
    assert_eq!(tag.as_bytes().unwrap(), b"ready");
    assert_eq!(fds, alloc::vec![]);
}

#[test]
fn ready_with_an_fd_is_ready_takes_no_fds() {
    let err = parse_args(&words(&[b"ready", b"3"])).unwrap_err();
    assert!(matches!(context_of(&err), FdsendError::ReadyTakesNoFds));
}

#[test]
fn ready_with_a_non_decimal_is_ready_takes_no_fds() {
    let err = parse_args(&words(&[b"ready", b"x"])).unwrap_err();
    assert!(matches!(context_of(&err), FdsendError::ReadyTakesNoFds));
}
