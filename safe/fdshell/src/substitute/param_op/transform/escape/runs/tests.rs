#![allow(clippy::unwrap_used)]

use alloc::vec::Vec;

use super::{cp_run, hex_digits, hex_run, octal_digit, octal_run, push_cp};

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

/// `push_cp` at every width's lower and upper edge, with a head bit set in
/// each width so the head mask's low bit is exercised: the encoding is
/// exact, byte by byte.
#[test]
fn push_cp_answers_every_width_edge_exactly() {
    let cases: &[(u32, &[u8])] = &[
        (0x7f, &[0x7f]),
        (0xff, &[0xc3, 0xbf]),
        (0x7ff, &[0xdf, 0xbf]),
        (0x800, &[0xe0, 0xa0, 0x80]),
        (0x1000, &[0xe1, 0x80, 0x80]),
        (0x3000, &[0xe3, 0x80, 0x80]),
        (0xffff, &[0xef, 0xbf, 0xbf]),
        (0x10000, &[0xf0, 0x90, 0x80, 0x80]),
        (0xc0000, &[0xf3, 0x80, 0x80, 0x80]),
        (0x1_fffff, &[0xf7, 0xbf, 0xbf, 0xbf]),
        (0x200000, &[0xf8, 0x88, 0x80, 0x80, 0x80]),
        (0x3_ffffff, &[0xfb, 0xbf, 0xbf, 0xbf, 0xbf]),
        (0x4000000, &[0xfc, 0x84, 0x80, 0x80, 0x80, 0x80]),
        (0x7fff_ffff, &[0xfd, 0xbf, 0xbf, 0xbf, 0xbf, 0xbf]),
    ];
    for &(cp, want) in cases {
        let mut out = Vec::new();
        push_cp(&mut out, cp);
        assert_eq!(out, want, "cp {cp:#x}");
    }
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
