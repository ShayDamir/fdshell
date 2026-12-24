#![cfg_attr(test, allow(clippy::unwrap_used))]

use std::process::Command;
use std::str;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

fn run(script: &str) -> std::process::Output {
    Command::new(BIN).args(["-c", script]).output().unwrap()
}

/// A `times` field in bash's minutes form: `^\d+m\d+\.\d{3}s$`, checked by
/// hand (no regex crate): digits before `m`, digits and a three-digit
/// fraction between `.` and the trailing `s`.
fn is_minutes_form(field: &str) -> bool {
    let Some((min, rest)) = field.split_once('m') else {
        return false;
    };
    let Some(rest) = rest.strip_suffix('s') else {
        return false;
    };
    let Some((sec, ms)) = rest.split_once('.') else {
        return false;
    };
    !min.is_empty()
        && !sec.is_empty()
        && ms.len() == 3
        && min.bytes().all(|b| b.is_ascii_digit())
        && sec.bytes().all(|b| b.is_ascii_digit())
        && ms.bytes().all(|b| b.is_ascii_digit())
}

/// bash's `times` layout: exactly two lines, each two space-separated
/// minutes-form fields — self user/sys, then children user/sys. No labels,
/// no tabs.
fn assert_two_minutes_lines(stdout: &str) {
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(
        lines.len(),
        2,
        "expected exactly two lines, stdout={stdout}"
    );
    for line in &lines {
        let fields: Vec<&str> = line.split(' ').collect();
        assert_eq!(
            fields.len(),
            2,
            "expected two space-separated fields, line={line:?}, stdout={stdout}"
        );
        assert!(
            fields.iter().all(|f| is_minutes_form(f)),
            "expected minutes-form fields, line={line:?}, stdout={stdout}"
        );
    }
    assert!(!stdout.contains('\t'), "no tabs, stdout={stdout}");
}

/// `times` prints two minutes-form lines (self, then children) and exits 0.
#[test]
fn times_prints_two_minutes_lines() {
    let out = run("times");
    assert_eq!(out.status.code(), Some(0));
    let stdout = str::from_utf8(&out.stdout).unwrap();
    assert_two_minutes_lines(stdout);
}

/// `builtin times` is accepted (the builtin-validation path allows it).
#[test]
fn builtin_times_accepted() {
    let out = run("builtin times");
    assert_eq!(out.status.code(), Some(0));
    let stdout = str::from_utf8(&out.stdout).unwrap();
    assert_two_minutes_lines(stdout);
}

/// Both lines are bare minutes-form pairs — no header or label lines.
#[test]
fn times_lines_are_minutes_form() {
    let out = run("times");
    let stdout = str::from_utf8(&out.stdout).unwrap();
    assert_two_minutes_lines(stdout);
    for label in ["User time", "System time", "Children"] {
        assert!(!stdout.contains(label), "no labels, stdout={stdout}");
    }
}

/// After burning CPU in the loop's forked children and reaping a backgrounded task
/// by name, the children's *total* CPU time (user + system) is > 0 ms. Which of the
/// two fields a reaped
/// child's CPU lands in is the kernel's accounting choice, so the assertion is
/// on the sum, never on user alone (LESSONS: "A CPU-burn timing test measures
/// nothing in a release build").
///
/// The `&>&j` capture sits on a **simple command** (`builtin true`), which is where
/// the family's pidvar spelling lives: written behind a block's closing keyword
/// (`… done &>&j`, the shape this test used before task #409) bash rejects the line
/// and fdshell reports its parse error, so nothing here would run (POSIX_COMPATIBILITY
/// "`&` names background tasks").
///
/// The loop bound is sized by two floors, not by the assertion (any non-zero sum
/// passes it): the `minutes` print floor — one field prints `0.000` below
/// 500 µs (half-up: 499 µs prints `0.000`, 500 µs prints `0.001`), the printed
/// sum only below ~1000 µs — and the nextest `slow-timeout` margin, since a
/// `slow-timeout` kill under a loaded `cargo mutants` sweep is a *false*
/// kill of every mutant in the copy (LESSONS: "A mutant caught by a flaky test
/// is a false kill"; the load figures are in the #267 bullet of "A CPU-burn timing
/// test measures nothing in a release build"). 500 iterations, 10 runs per
/// profile, children line measured 2026-11-03 on this spelling in the old
/// centisecond form (debug `6.09`–`6.58` user + `0.70`–`1.08` system, release
/// `4.84`–`5.17` user +
/// `0.39`–`0.66` system —
/// worst field `0.39` = 3900 µs, 7.8× the new 500 µs per-field print floor; the pre-#409
/// spelling, with the burn's CPU landing in the same line, measured
/// `5.65`–`7.19` + `0.73`–`1.36` debug and `3.73`–`4.24` + `0.28`–`0.50` release). The
/// 5000-iteration burn this replaces needed 25.8–26.4 s of wall in 8 concurrent
/// suite runs and so died at the 10 s period; `.config/nextest.toml` widens this
/// test's kill, never the period.
#[test]
fn times_children_total_time_increases_after_wait() {
    let out =
        run("n=0; while [ $n -lt 500 ]; do n=$((n+1)); done; builtin true &>&j; waitpid &j; times");
    let stdout = str::from_utf8(&out.stdout).unwrap();
    // The children line is the last line: `<user> <sys>` in minutes form.
    // Both fields are read as integer total milliseconds so the assertion
    // below is on their sum: `> 0` reads "the report is non-degenerate",
    // never "the burn ran".
    let child_line = stdout.lines().last().unwrap();
    let fields: Vec<&str> = child_line.split(' ').collect();
    let user_ms = minutes_form_to_total_ms(fields.first().copied().unwrap());
    let sys_ms = minutes_form_to_total_ms(fields.get(1).copied().unwrap());
    assert!(
        user_ms + sys_ms > 0,
        "expected children CPU time (user + system) > 0 ms, got {user_ms} + {sys_ms}; stdout={stdout}"
    );
}

/// Total milliseconds of a minutes-form field (`1m1.235s` → 61235).
fn minutes_form_to_total_ms(field: &str) -> u64 {
    let (min, rest) = field.split_once('m').unwrap();
    let rest = rest.strip_suffix('s').unwrap();
    let (sec, ms) = rest.split_once('.').unwrap();
    min.parse::<u64>().unwrap() * 60_000
        + sec.parse::<u64>().unwrap() * 1_000
        + ms.parse::<u64>().unwrap()
}

/// Task #767: `times` writes its two lines to the user's stdout, and a full
/// destination is a fact about their environment they can act on (§4.7), so the
/// write failure propagates at rc 1 through `CmdError::ListingWriteFailed` —
/// #578's coordinate, the `hash`/`jobs` precedent. bash says
/// `times: write error: No space left on device` at rc 1; fdshell says it in its
/// own words at rc 1. The output is never empty (the two lines are fixed), so
/// the probe really issues a syscall, and the row pins text and rc, never an
/// `at …` frame (debug builds add them).
#[test]
fn times_write_failure_is_reported() {
    let out = run("times > /dev/full");
    let stderr = str::from_utf8(&out.stderr).unwrap();
    assert_eq!(
        out.status.code(),
        Some(1),
        "the write failure is reported, not dropped: stderr={stderr:?}"
    );
    assert!(out.stdout.is_empty(), "nothing reaches stdout");
    assert!(
        stderr.contains("times: failed to write to standard output"),
        "the variant's own text: {stderr}"
    );
}
