#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
use super::{percent, value};
use alloc::vec::Vec;

/// One value at a precision, the minutes form when `lng`.
fn rendered(us: u64, prec: u8, lng: bool) -> Vec<u8> {
    let mut out = Vec::new();
    value(us, prec, lng, &mut out);
    out
}

/// The `%P` CPU percent from user/sys/real microseconds.
fn rendered_percent(user: u64, sys: u64, real: u64) -> Vec<u8> {
    let mut out = Vec::new();
    percent(user, sys, real, &mut out);
    out
}

#[test]
fn rounding_is_half_up() {
    assert_eq!(rendered(104_400, 3, false), b"0.104");
    assert_eq!(rendered(104_500, 3, false), b"0.105");
}

#[test]
fn the_rounded_second_does_not_carry() {
    // bash's quirk, measured: the rounded digit slot overflows to `:` —
    // `'0' + 10` is `:`, and the seconds digit stays untouched.
    assert_eq!(rendered(999_999, 3, false), b"0.:00");
    assert_eq!(rendered(1_999_999, 3, false), b"1.:00");
}

#[test]
fn precision_zero_is_bare_and_six_is_exact() {
    assert_eq!(rendered(104_000, 0, false), b"0");
    assert_eq!(rendered(104_000, 0, true), b"0m0s");
    assert_eq!(rendered(999_999, 6, false), b"0.999999");
}

#[test]
fn the_minutes_form_decomposes_without_padding() {
    assert_eq!(rendered(61_234_567, 3, true), b"1m1.235s");
    assert_eq!(rendered(60_000_000, 3, true), b"1m0.000s");
}

#[test]
fn percent_renders_the_integer_part_only() {
    // cpu = 1940 * 10000 / 100000 = 194 → 1.00 (the fraction is always `00`).
    assert_eq!(rendered_percent(1_940, 0, 100_000), b"1.00");
    // cpu = 10050 → 100.00.
    assert_eq!(rendered_percent(100_500, 0, 100_000), b"100.00");
    // real == 0 reports 0.
    assert_eq!(rendered_percent(1_000, 500, 0), b"0.00");
}
