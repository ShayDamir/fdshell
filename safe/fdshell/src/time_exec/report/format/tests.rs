#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
use super::*;
use crate::time_exec::report::Start;
use sys::ShortCStr;

fn minutes_bytes(us: u64) -> Vec<u8> {
    let mut out = Vec::new();
    minutes(us, &mut out);
    out
}

#[test]
fn minutes_is_the_times_builtin_layout() {
    // bash's `times` `print_timeval`/`timeval_to_secs(..., 1000)`: half-up
    // to milliseconds, carrying into the seconds (and minutes) — unlike the
    // `mkfmt` port, which does not carry.
    assert_eq!(minutes_bytes(0), b"0m0.000s".to_vec());
    assert_eq!(minutes_bytes(104_499), b"0m0.104s".to_vec());
    assert_eq!(minutes_bytes(104_500), b"0m0.105s".to_vec());
    assert_eq!(minutes_bytes(999_499), b"0m0.999s".to_vec());
    assert_eq!(minutes_bytes(999_500), b"0m1.000s".to_vec());
    assert_eq!(minutes_bytes(999_999), b"0m1.000s".to_vec());
    assert_eq!(minutes_bytes(59_999_500), b"1m0.000s".to_vec());
    assert_eq!(minutes_bytes(61_234_567), b"1m1.235s".to_vec());
    assert_eq!(minutes_bytes(60_000_000), b"1m0.000s".to_vec());
}

#[test]
fn seconds_is_the_posix_unit() {
    // `time -p` prints seconds, not centiseconds: a tenth of a second is 0.10.
    assert_eq!(seconds_bytes(0), b"0.00".to_vec());
    assert_eq!(seconds_bytes(100_000), b"0.10".to_vec());
    assert_eq!(seconds_bytes(1_000_000), b"1.00".to_vec());
    assert_eq!(seconds_bytes(30_051_000), b"30.05".to_vec());
    // bash rounds half-up through mkfmt (task #727): 0.105 → 0.11.
    assert_eq!(seconds_bytes(105_000), b"0.11".to_vec());
    // The rounded second does not carry — bash's quirk (bug #68745), measured
    // on bash 5.3.20: the digit slot holds 10, and `'0' + 10` is `:`.
    assert_eq!(seconds_bytes(999_999), b"0.:0".to_vec());
}

fn seconds_bytes(us: u64) -> Vec<u8> {
    let mut out = Vec::new();
    seconds(us, &mut out);
    out
}

fn clock_bytes(us: u64) -> Vec<u8> {
    let mut out = Vec::new();
    clock(us, &mut out);
    out
}

#[test]
fn clock_is_bashs_minutes_layout() {
    assert_eq!(clock_bytes(0), b"0m0.000s".to_vec());
    assert_eq!(clock_bytes(1_000_000), b"0m1.000s".to_vec());
    assert_eq!(clock_bytes(60_000_000), b"1m0.000s".to_vec());
    // Exact at prec 3, unchanged: 104_000 µs.
    assert_eq!(clock_bytes(104_000), b"0m0.104s".to_vec());
    // Half-up rounding (task #727): 104_500 µs rounds up where fdshell used
    // to truncate, and 61_234_567 µs rounds 1.234 → 1.235.
    assert_eq!(clock_bytes(104_500), b"0m0.105s".to_vec());
    assert_eq!(clock_bytes(61_234_567), b"1m1.235s".to_vec());
    // The no-carry edge, measured on bash 5.3.20 (`real 0m0.:00s`).
    assert_eq!(clock_bytes(999_999), b"0m0.:00s".to_vec());
}

#[test]
fn posix_report_is_the_three_line_layout() {
    let out = report(true, 104_000, 20_000, 10_000);
    assert_eq!(out, b"real 0.10\nuser 0.02\nsys 0.01\n".to_vec());
}

#[test]
fn default_report_leads_with_a_blank_line() {
    let out = report(false, 104_000, 2_000, 1_000);
    assert_eq!(
        out,
        b"\nreal\t0m0.104s\nuser\t0m0.002s\nsys\t0m0.001s\n".to_vec()
    );
}

#[test]
fn zero_snapshot_reports_zeros() {
    assert_eq!(
        report(true, 0, 0, 0),
        b"real 0.00\nuser 0.00\nsys 0.00\n".to_vec()
    );
    assert_eq!(
        report(false, 0, 0, 0),
        b"\nreal\t0m0.000s\nuser\t0m0.000s\nsys\t0m0.000s\n".to_vec()
    );
}

/// The two layouts of a real delta, so the report text is pinned end to end.
#[test]
fn elapsed_report_layouts() {
    let start = Start {
        real: 0,
        user: 0,
        sys: 0,
    };
    let end = Start {
        real: 104_000,
        user: 20_000,
        sys: 10_000,
    };
    let elapsed = start.elapsed(&end);
    assert_eq!(
        report(true, elapsed.real, elapsed.user, elapsed.sys),
        b"real 0.10\nuser 0.02\nsys 0.01\n".to_vec()
    );
    assert_eq!(
        report(false, elapsed.real, elapsed.user, elapsed.sys),
        b"\nreal\t0m0.104s\nuser\t0m0.020s\nsys\t0m0.010s\n".to_vec()
    );
}

/// The dispatch of `render` (task #206): `-p` wins over a set `TIMEFORMAT`,
/// unset keeps the default layout, an empty value prints nothing, a custom
/// value goes through the formatter, and an invalid character answers the
/// offending byte (the caller warns and prints nothing — bash's `internal_error`
/// + `return` drops the whole report).
#[test]
fn render_dispatch_follows_bashs_rules() {
    let (real, user, sys_us) = (104_000, 20_000, 10_000);
    assert_eq!(
        render(Some(&ShortCStr::from(c"%R")), true, real, user, sys_us).unwrap(),
        b"real 0.10\nuser 0.02\nsys 0.01\n"
    );
    assert_eq!(
        render(None, false, real, user, sys_us).unwrap(),
        "\nreal\t0m0.104s\nuser\t0m0.020s\nsys\t0m0.010s\n".as_bytes()
    );
    assert_eq!(
        render(Some(&ShortCStr::new()), false, real, user, sys_us).unwrap(),
        b""
    );
    assert_eq!(
        render(Some(&ShortCStr::from(c"%R")), false, real, user, sys_us).unwrap(),
        b"0.104\n"
    );
    assert_eq!(
        render(Some(&ShortCStr::from(c"%x")), false, real, user, sys_us),
        Err(b'x')
    );
}
