#![allow(clippy::unwrap_used)]

use alloc::vec::Vec;

use super::*;
use crate::error::{BuiltinError, ModeParseError};
use sys::ShortCStr;

fn shorts(words: &[&str]) -> Vec<ShortCStr> {
    words
        .iter()
        .map(|w| ShortCStr::from_slice(w.as_bytes()).unwrap())
        .collect()
}

#[test]
fn wants_help_short_answers_in_any_position() {
    assert!(wants_help_short(&shorts(&["--help"])));
    assert!(wants_help_short(&shorts(&["%CWD", "-h"])));
    assert!(!wants_help_short(&shorts(&["%CWD", "bin"])));
    assert!(!wants_help_short(&[]));
}

fn split_ok(arg: &CStr) -> (&[u8], Option<&CStr>) {
    split(arg).unwrap()
}

#[test]
fn split_plain_arg_has_no_value() {
    let (key, val) = split_ok(c"hello");
    assert_eq!(key, b"hello");
    assert!(val.is_none());
}

#[test]
fn split_eq_splits_key_and_value() {
    let (key, val) = split_ok(c"--mode=755");
    assert_eq!(key, b"--mode");
    assert_eq!(val.map(|v| v.to_bytes()), Some(b"755".as_slice()));
}

#[test]
fn split_empty_value_stays_a_value() {
    let (key, val) = split_ok(c"key=");
    assert_eq!(key, b"key");
    assert_eq!(val.map(|v| v.to_bytes()), Some(b"".as_slice()));
}

#[test]
fn next_val_prefers_the_attached_value() {
    let mut i = 3;
    let got = next_val(&[c"a", c"b"], &mut i, Some(c"attached")).unwrap();
    assert_eq!(got.to_bytes(), b"attached");
    assert_eq!(i, 3);
}

#[test]
fn next_val_takes_and_advances_past_the_next_arg() {
    let mut i = 0;
    let got = next_val(&[c"first", c"second"], &mut i, None).unwrap();
    assert_eq!(got.to_bytes(), b"first");
    assert_eq!(i, 1);
}

#[test]
fn next_val_missing_arg_reports_arg() {
    let mut i = 0;
    let Err(err) = next_val(&[], &mut i, None) else {
        panic!("expected Err");
    };
    assert!(matches!(
        err.current_context(),
        BuiltinError::InvalidArgument("arg")
    ));
}

#[test]
fn parse_mode_hex_prefix() {
    assert_eq!(parse_mode(c"0x1ff").unwrap(), 0o777);
}

#[test]
fn parse_mode_octal_prefix() {
    assert_eq!(parse_mode(c"0o755").unwrap(), 0o755);
}

#[test]
fn parse_mode_plain_is_octal() {
    assert_eq!(parse_mode(c"755").unwrap(), 0o755);
}

#[test]
fn parse_mode_bad_digit_is_parse_failed() {
    let Err(err) = parse_mode(c"9") else {
        panic!("expected Err");
    };
    assert!(matches!(err.current_context(), ModeParseError::ParseFailed));
}

#[test]
fn parse_mode_bad_utf8_is_utf8_error() {
    let raw = std::ffi::CString::new(std::vec![0xff]).unwrap();
    let Err(err) = parse_mode(raw.as_c_str()) else {
        panic!("expected Err");
    };
    assert!(matches!(err.current_context(), ModeParseError::Utf8));
}

#[test]
fn parse_dirfd_at_fdcwd_is_none() {
    assert!(parse_dirfd(c"AT_FDCWD").unwrap().is_none());
}

#[test]
fn parse_dirfd_bad_value_is_syscall_error() {
    let Err(err) = parse_dirfd(c"bogus") else {
        panic!("expected Err");
    };
    assert!(matches!(err.current_context(), BuiltinError::Syscall));
}
