// mutants: --include-test fdshell --include-test repl

use alloc::vec::Vec;

/// Two digits, zero-padded — the clock fields are all in `0..=59` (or `1..=12`
/// for the 12-hour one), so one division answers the tens.
pub(super) fn push_two(out: &mut Vec<u8>, value: usize) {
    out.push(b'0' + (value / 10) as u8);
    out.push(b'0' + (value % 10) as u8);
}

/// The day of month, space-padded to width two (`%e`).
pub(super) fn push_day(out: &mut Vec<u8>, day: usize) {
    if day < 10 {
        out.push(b' ');
        out.push(b'0' + day as u8);
    } else {
        push_two(out, day);
    }
}

/// `HH:MM:SS`.
pub(super) fn push_hms(out: &mut Vec<u8>, hour: usize, minute: usize, second: usize) {
    push_two(out, hour);
    out.push(b':');
    push_two(out, minute);
    out.push(b':');
    push_two(out, second);
}

/// `%a`, the C-locale weekday names in table order (`Sun..Sat`); 1970-01-01
/// is a Thursday, pinned by the epoch row. Out of range draws the fallback,
/// pinned by `the_lookup_fallback_is_pinned`.
pub(super) fn weekday_name(index: usize) -> &'static str {
    WEEKDAYS.get(index).copied().unwrap_or_default()
}

/// `%b`, the C-locale month names; same fallback posture as `weekday_name`.
pub(super) fn month_name(index: usize) -> &'static str {
    MONTHS.get(index).copied().unwrap_or_default()
}

const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
