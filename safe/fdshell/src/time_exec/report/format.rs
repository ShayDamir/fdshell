// mutants: -C --lib -C --test -C time -- -E 'test(/^time_exec::/) | binary(time)'

//! The `time` report's **text**: the two layouts, the `TIMEFORMAT` dispatch,
//! and the three unit formatters. Extracted from `time_exec/report.rs` for
//! the line budget (task #456); the clock/rusage snapshots stay in the parent.
//! Both fixed layouts render through the shared `mkfmt` port (`timespec`):
//! bash 5.3 rounds half-up and does not carry the rounded second (bug
//! #68745) — the port reproduces the quirk.

mod timeformat;
mod timespec;

use alloc::vec::Vec;

use sys::ShortCStr;

/// The report bytes for the environment's `TIMEFORMAT`: `-p` wins over it
/// (bash: `if (posix_time) time_format = POSIX_TIMEFORMAT`), unset keeps the
/// default layout, an empty value prints nothing (bash: `time_format &&
/// *time_format`), and a custom value goes through `timeformat::render`.
/// `Err(bad)` is the offending format byte — the caller warns and prints
/// nothing (bash's `internal_error` + `return`: the whole report is lost).
pub(in crate::time_exec::report) fn render(
    fmt: Option<&ShortCStr>,
    posix: bool,
    real: u64,
    user: u64,
    sys_us: u64,
) -> Result<Vec<u8>, u8> {
    match (posix, fmt) {
        (true, _) | (false, None) => Ok(report(posix, real, user, sys_us)),
        (false, Some(fmt)) if fmt.is_empty() => Ok(Vec::new()),
        (false, Some(fmt)) => timeformat::render(fmt, real, user, sys_us),
    }
}

/// The report bytes: the POSIX `-p` layout, or bash's default (a leading empty
/// line, tab-separated `N m N.NNN s` values).
pub(in crate::time_exec::report) fn report(
    posix: bool,
    real: u64,
    user: u64,
    sys_us: u64,
) -> Vec<u8> {
    let mut out = Vec::new();
    if posix {
        for (label, us) in [("real", real), ("user", user), ("sys", sys_us)] {
            out.extend_from_slice(label.as_bytes());
            out.push(b' ');
            seconds(us, &mut out);
            out.push(b'\n');
        }
    } else {
        out.push(b'\n');
        for (label, us) in [("real", real), ("user", user), ("sys", sys_us)] {
            out.extend_from_slice(label.as_bytes());
            out.push(b'\t');
            clock(us, &mut out);
            out.push(b'\n');
        }
    }
    out
}

/// Microseconds as bash's `times` `N m N.NNN s` minutes form, appended to
/// `out`: `print_timeval` through `timeval_to_secs(..., 1000)` — half-up
/// rounding to milliseconds, carrying into the seconds (and minutes) when the
/// rounded fraction reaches 1000. A different renderer from the `mkfmt` port
/// in `timespec`: that one does not carry. The decimal point is a fixed `.`
/// (no locale in this crate; matches C-locale bash).
pub(crate) fn minutes(us: u64, out: &mut Vec<u8>) {
    let mut sec = us / 1_000_000;
    let mut ms = (us % 1_000_000 + 500) / 1000;
    if ms == 1_000 {
        ms = 0;
        sec += 1;
    }
    push_decimal(out, sec / 60);
    out.push(b'm');
    push_decimal(out, sec % 60);
    out.push(b'.');
    push_decimal(out, ms / 100);
    out.push(b'0' + ((ms / 10) % 10) as u8);
    out.push(b'0' + (ms % 10) as u8);
    out.push(b's');
}

/// Microseconds as the POSIX `time -p` unit: bash's `%2R` through the shared
/// mkfmt renderer — half-up rounding, the rounded second does not carry.
fn seconds(us: u64, out: &mut Vec<u8>) {
    rendered(us, 2, false, out);
}

/// Microseconds as bash's default-layout `N m N.NNN s`: bash's `%3lR` through
/// the shared mkfmt renderer.
fn clock(us: u64, out: &mut Vec<u8>) {
    rendered(us, 3, true, out);
}

/// One value through the shared mkfmt renderer, appended to `out`.
fn rendered(us: u64, prec: u8, lng: bool, out: &mut Vec<u8>) {
    timespec::value(us, prec, lng, out);
}

/// The decimal digits of `v` (most significant first), pushed directly.
fn push_decimal(out: &mut Vec<u8>, mut v: u64) {
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    loop {
        i -= 1;
        if let Some(slot) = buf.get_mut(i) {
            *slot = b'0' + (v % 10) as u8;
        }
        v /= 10;
        if v == 0 {
            break;
        }
    }
    out.extend_from_slice(buf.get(i..).unwrap_or(&[]));
}

#[cfg(test)]
mod tests;
