#![allow(clippy::unwrap_used)]

use alloc::vec::Vec;

use super::{cp_run, hex_digits, hex_run, octal_digit, octal_run};

/// The runners answer `(next, stop)`: a NUL answer stops the walk, every
/// other answer does not — the `false` halves the output-only rows cannot
/// see, because an escape at the end of the input truncates nothing either
/// way.
#[test]
fn the_stop_bit_distinguishes_nul_from_a_plain_answer() {
    let mut out = Vec::new();
    assert_eq!(hex_run(b"\\x00", 0, &mut out, 2), (4, true));
    assert!(out.is_empty());

    let mut out = Vec::new();
    assert_eq!(hex_run(b"\\x41z", 0, &mut out, 2), (4, false));
    assert_eq!(out, b"A");

    let mut out = Vec::new();
    assert_eq!(cp_run(b"\\u0000", 0, &mut out, 4), (6, true));
    assert!(out.is_empty());

    let mut out = Vec::new();
    assert_eq!(cp_run(b"\\u0041z", 0, &mut out, 4), (6, false));
    assert_eq!(out, b"A");

    let mut out = Vec::new();
    assert_eq!(octal_run(b"\\0", 0, &mut out), (2, true));
    assert!(out.is_empty());

    let mut out = Vec::new();
    assert_eq!(octal_run(b"\\101z", 0, &mut out), (4, false));
    assert_eq!(out, b"A");
}

/// A run at a non-zero `i` consumes only its own bytes: the `i` shadowing
/// mutants answer from the input's start instead.
#[test]
fn a_run_at_a_nonzero_start_reads_its_own_bytes() {
    let mut out = Vec::new();
    assert_eq!(hex_run(b"zz\\x41", 2, &mut out, 2), (6, false));
    assert_eq!(out, b"A");

    let mut out = Vec::new();
    assert_eq!(cp_run(b"zz\\u0041", 2, &mut out, 4), (8, false));
    assert_eq!(out, b"A");

    let mut out = Vec::new();
    assert_eq!(octal_run(b"zz\\101", 2, &mut out), (6, false));
    assert_eq!(out, b"A");
}

/// `max` is a cap, not a target: one extra digit past it stays literal, so
/// widening `max` by one changes the answer.
#[test]
fn the_max_digit_cap_leaves_the_extra_digit() {
    let mut out = Vec::new();
    assert_eq!(hex_run(b"\\x414", 0, &mut out, 2), (4, false));
    assert_eq!(out, b"A");

    let mut out = Vec::new();
    assert_eq!(cp_run(b"\\u00411", 0, &mut out, 4), (6, false));
    assert_eq!(out, b"A");

    assert_eq!(hex_digits(b"414", 0, 2), (Some(0x41), 2));
    assert_eq!(hex_digits(b"4", 0, 2), (Some(4), 1));
    assert_eq!(hex_digits(b"z", 0, 2), (None, 0));
}

/// Past the six-byte range the codepoint answers NUL (stop), never a byte.
#[test]
fn a_codepoint_past_the_six_byte_range_stops() {
    let mut out = Vec::new();
    assert_eq!(cp_run(b"\\U80000000", 0, &mut out, 8), (10, true));
    assert!(out.is_empty());
    let mut out = Vec::new();
    assert_eq!(cp_run(b"\\UFFFFFFFF", 0, &mut out, 8), (10, true));
    assert!(out.is_empty());
}

/// The digit predicates answer `None` just outside their bands, including
/// the byte below `'0'` (where the checked subtraction fails).
#[test]
fn digit_predicates_answer_none_outside_their_bands() {
    assert_eq!(octal_digit(b'0'), Some(0));
    assert_eq!(octal_digit(b'7'), Some(7));
    assert_eq!(octal_digit(b'8'), None);
    assert_eq!(octal_digit(b'/'), None);
}
