#![allow(clippy::unwrap_used)]

use alloc::ffi::CString;
use alloc::vec::Vec;

use core::ffi::CStr;
use error_stack::Report;
use sys::ShortCStr;

use crate::error::BuiltinError;

use super::{fd_var, parse_count, two_fd_vars};

fn token(bytes: &[u8]) -> ShortCStr {
    ShortCStr::from_vec(bytes.to_vec()).unwrap()
}

fn is(e: &Report<BuiltinError>, what: &'static str) -> bool {
    matches!(
        e.current_context(),
        BuiltinError::InvalidArgument(s) if *s == what
    )
}

fn parse(args: &[&str]) -> Result<(ShortCStr, ShortCStr, Option<u64>), Report<BuiltinError>> {
    let cs: Vec<CString> = args.iter().map(|a| CString::new(*a).unwrap()).collect();
    let refs: Vec<&CStr> = cs.iter().map(|s| s.as_c_str()).collect();
    let origs: Vec<ShortCStr> = args
        .iter()
        .map(|a| ShortCStr::from_vec(a.as_bytes().to_vec()).unwrap())
        .collect();
    two_fd_vars(&refs, &origs)
}

#[test]
fn fd_var_strips_percent() {
    let name = fd_var(&token(b"%in"), "in fd var").unwrap();
    assert_eq!(name.as_bytes().unwrap(), b"in");
}

#[test]
fn fd_var_requires_percent() {
    assert!(is(
        &fd_var(&token(b"in"), "in fd var").unwrap_err(),
        "in fd var"
    ));
}

#[test]
fn fd_var_rejects_empty_name() {
    assert!(is(
        &fd_var(&token(b"%"), "in fd var").unwrap_err(),
        "in fd var"
    ));
}

#[test]
fn fd_var_rejects_embedded_percent() {
    assert!(is(
        &fd_var(&token(b"%a%b"), "out fd var").unwrap_err(),
        "out fd var"
    ));
}

#[test]
fn parse_count_parses_decimal() {
    assert_eq!(parse_count(&token(b"100")).unwrap(), 100);
    assert_eq!(parse_count(&token(b"0")).unwrap(), 0);
}

#[test]
fn parse_count_rejects_non_numeric() {
    assert!(is(&parse_count(&token(b"abc")).unwrap_err(), "count"));
}

#[test]
fn parse_count_rejects_negative() {
    assert!(is(&parse_count(&token(b"-5")).unwrap_err(), "count"));
}

#[test]
fn parse_count_rejects_overflow() {
    assert!(is(
        &parse_count(&token(b"99999999999999999999911")).unwrap_err(),
        "count"
    ));
}

#[test]
fn parse_count_rejects_non_utf8() {
    assert!(is(
        &parse_count(&token(&[0xFF, b'0'])).unwrap_err(),
        "count"
    ));
}

#[test]
fn two_fd_vars_parses_operands_and_count() {
    let (in_var, out_var, count) = parse(&["%in", "%out", "100"]).unwrap();
    assert_eq!(in_var.as_bytes().unwrap(), b"in");
    assert_eq!(out_var.as_bytes().unwrap(), b"out");
    assert_eq!(count, Some(100));
}

#[test]
fn two_fd_vars_count_is_optional() {
    let (_in_var, _out_var, count) = parse(&["%in", "%out"]).unwrap();
    assert_eq!(count, None);
}

#[test]
fn two_fd_vars_help_on_help_flag() {
    for args in [&["%in", "%out", "--help"][..], &["%in", "%out", "-h"][..]] {
        assert!(matches!(
            parse(args).unwrap_err().current_context(),
            BuiltinError::Help
        ));
    }
}

#[test]
fn two_fd_vars_requires_in_var() {
    assert!(matches!(
        parse(&[]).unwrap_err().current_context(),
        BuiltinError::MissingArgument("in fd var")
    ));
}

#[test]
fn two_fd_vars_requires_out_var() {
    assert!(matches!(
        parse(&["%in"]).unwrap_err().current_context(),
        BuiltinError::MissingArgument("out fd var")
    ));
}

#[test]
fn two_fd_vars_rejects_extra_positional() {
    assert!(is(
        &parse(&["%in", "%out", "100", "extra"]).unwrap_err(),
        "arg"
    ));
}
