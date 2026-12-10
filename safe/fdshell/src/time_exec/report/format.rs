// mutants: -C --lib -C --test -C time -- -E 'test(/^time_exec::/) | binary(time)'

//! The `time` report's **text**: the two layouts, the `TIMEFORMAT` dispatch,
//! and the three unit formatters. Extracted from `time_exec/report.rs` for
//! the line budget (task #456); the clock/rusage snapshots stay in the parent.

mod timeformat;
mod timespec;

use alloc::format;
use alloc::string::String;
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
        (true, _) | (false, None) => Ok(report(posix, real, user, sys_us).into_bytes()),
        (false, Some(fmt)) if fmt.is_empty() => Ok(Vec::new()),
        (false, Some(fmt)) => timeformat::render(fmt, real, user, sys_us),
    }
}

/// The report text: the POSIX `-p` layout, or bash's default (a leading empty
/// line, tab-separated `N m N.NNN s` values).
pub(in crate::time_exec::report) fn report(
    posix: bool,
    real: u64,
    user: u64,
    sys_us: u64,
) -> String {
    if posix {
        return format!(
            "real {}\nuser {}\nsys {}\n",
            seconds(real),
            seconds(user),
            seconds(sys_us)
        );
    }
    format!(
        "\nreal\t{}\nuser\t{}\nsys\t{}\n",
        clock(real),
        clock(user),
        clock(sys_us)
    )
}

/// Microseconds as bash's `N.NN` centiseconds (the unit the `times` builtin
/// prints, which pins the same conversion).
pub(crate) fn centis(us: u64) -> String {
    format!("{}.{:02}", us / 10_000, (us / 100) % 100)
}

/// Microseconds as the POSIX `time -p` unit: whole seconds plus two fractional
/// digits (`real 0.10` for a tenth of a second).
fn seconds(us: u64) -> String {
    format!("{}.{:02}", us / 1_000_000, (us / 10_000) % 100)
}

/// Microseconds as bash's default-layout `N m N.NNN s` (integer math).
fn clock(us: u64) -> String {
    format!(
        "{}m{}.{:03}s",
        us / 60_000_000,
        (us / 1_000_000) % 60,
        (us / 1_000) % 1_000
    )
}

#[cfg(test)]
mod tests;
