#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
use super::*;
use crate::time_exec::report::Start;
use sys::ShortCStr;

#[test]
fn minutes_is_the_times_builtin_layout() {
    // bash's `times` `print_timeval`/`timeval_to_secs(..., 1000)`: half-up
    // to milliseconds, carrying into the seconds (and minutes) — unlike the
    // `mkfmt` port, which does not carry.
    assert_eq!(minutes(0), "0m0.000s");
    assert_eq!(minutes(104_499), "0m0.104s");
    assert_eq!(minutes(104_500), "0m0.105s");
    assert_eq!(minutes(999_499), "0m0.999s");
    assert_eq!(minutes(999_500), "0m1.000s");
    assert_eq!(minutes(999_999), "0m1.000s");
    assert_eq!(minutes(59_999_500), "1m0.000s");
    assert_eq!(minutes(61_234_567), "1m1.235s");
    assert_eq!(minutes(60_000_000), "1m0.000s");
}

#[test]
fn seconds_is_the_posix_unit() {
    // `time -p` prints seconds, not centiseconds: a tenth of a second is 0.10.
    assert_eq!(seconds(0), "0.00");
    assert_eq!(seconds(100_000), "0.10");
    assert_eq!(seconds(1_000_000), "1.00");
    assert_eq!(seconds(30_051_000), "30.05");
    // bash rounds half-up through mkfmt (task #727): 0.105 → 0.11.
    assert_eq!(seconds(105_000), "0.11");
    // The rounded second does not carry — bash's quirk (bug #68745), measured
    // on bash 5.3.20: the digit slot holds 10, and `'0' + 10` is `:`.
    assert_eq!(seconds(999_999), "0.:0");
}

#[test]
fn clock_is_bashs_minutes_layout() {
    assert_eq!(clock(0), "0m0.000s");
    assert_eq!(clock(1_000_000), "0m1.000s");
    assert_eq!(clock(60_000_000), "1m0.000s");
    // Exact at prec 3, unchanged: 104_000 µs.
    assert_eq!(clock(104_000), "0m0.104s");
    // Half-up rounding (task #727): 104_500 µs rounds up where fdshell used
    // to truncate, and 61_234_567 µs rounds 1.234 → 1.235.
    assert_eq!(clock(104_500), "0m0.105s");
    assert_eq!(clock(61_234_567), "1m1.235s");
    // The no-carry edge, measured on bash 5.3.20 (`real 0m0.:00s`).
    assert_eq!(clock(999_999), "0m0.:00s");
}

#[test]
fn posix_report_is_the_three_line_layout() {
    let out = report(true, 104_000, 20_000, 10_000);
    assert_eq!(out, "real 0.10\nuser 0.02\nsys 0.01\n");
}

#[test]
fn default_report_leads_with_a_blank_line() {
    let out = report(false, 104_000, 2_000, 1_000);
    assert_eq!(out, "\nreal\t0m0.104s\nuser\t0m0.002s\nsys\t0m0.001s\n");
}

#[test]
fn zero_snapshot_reports_zeros() {
    assert_eq!(report(true, 0, 0, 0), "real 0.00\nuser 0.00\nsys 0.00\n");
    assert_eq!(
        report(false, 0, 0, 0),
        "\nreal\t0m0.000s\nuser\t0m0.000s\nsys\t0m0.000s\n"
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
        "real 0.10\nuser 0.02\nsys 0.01\n"
    );
    assert_eq!(
        report(false, elapsed.real, elapsed.user, elapsed.sys),
        "\nreal\t0m0.104s\nuser\t0m0.020s\nsys\t0m0.010s\n"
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
