#![allow(clippy::unwrap_used)]

use super::append_capped;
use crate::app::AppError;
use alloc::vec::Vec;

#[test]
fn under_limit_append_extends_buf() {
    let mut buf = Vec::new();
    append_capped(&mut buf, b"abc", 1024).unwrap();
    assert_eq!(buf, b"abc");
}

#[test]
fn exactly_at_limit_append_succeeds() {
    // A line of exactly `limit` bytes is allowed (the documented
    // convention shared with `cli::load_script`).
    let mut buf = Vec::new();
    append_capped(&mut buf, b"abcd", 4).unwrap();
    assert_eq!(buf, b"abcd");
}

#[test]
fn one_byte_over_limit_fails_and_leaves_buf_unchanged() {
    let mut buf = b"ab".to_vec();
    let e = append_capped(&mut buf, b"cde", 4).unwrap_err();
    assert!(matches!(e.current_context(), AppError::LineTooLarge));
    assert_eq!(buf, b"ab");
}

#[test]
fn accumulation_across_calls_fails_on_the_second() {
    let mut buf = Vec::new();
    append_capped(&mut buf, b"ab", 4).unwrap();
    let e = append_capped(&mut buf, b"cde", 4).unwrap_err();
    assert!(matches!(e.current_context(), AppError::LineTooLarge));
    assert_eq!(buf, b"ab");
}
