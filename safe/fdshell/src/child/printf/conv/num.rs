// mutants: -C --lib -C --test -C printf -- -E 'test(/^child::printf::/) | binary(printf)'

//! Numeric argument parsing for the `printf` conversions, with bash error
//! reporting. Failures report to the `Sink` and fall back to 0 / the clamp.

use core::ffi::CStr;
use sys::ShortCStr;

use super::super::Sink;
use super::next_arg;

/// The next argument parsed as a base-0 signed integer (for `d`/`i` and `*`
/// fields), with bash error reporting. A missing argument is `0` with no error.
pub(super) fn next_int(rest: &mut &[&CStr], sink: &mut Sink) -> i64 {
    let Some(a) = next_arg(rest) else {
        return 0;
    };
    match to_shortcstr(a).parse_base0_int() {
        sys::IntParse::Exact(v) => v,
        sys::IntParse::Overflow(v) => {
            sink.report_num(a.to_bytes(), "Numerical result out of range");
            v
        }
        // Bash prints the parsed prefix value (not 0) on a trailing-junk error.
        sys::IntParse::Trailing(v) => {
            sink.report_num(a.to_bytes(), num_reason(a.to_bytes()));
            v
        }
        sys::IntParse::Nothing => {
            sink.report_num(a.to_bytes(), num_reason(a.to_bytes()));
            0
        }
    }
}

/// The next argument parsed as a base-0 unsigned integer (for `u`/`o`/`x`/`X`),
/// with bash error reporting. Values in `(i64::MAX, u64::MAX]` are valid; a
/// negative input wraps in two's complement. A missing argument is `0`.
pub(super) fn next_uint(rest: &mut &[&CStr], sink: &mut Sink) -> u64 {
    let Some(a) = next_arg(rest) else {
        return 0;
    };
    match to_shortcstr(a).parse_base0_uint() {
        sys::UintParse::Exact(v) => v,
        sys::UintParse::Overflow(v) => {
            sink.report_num(a.to_bytes(), "Numerical result out of range");
            v
        }
        sys::UintParse::Trailing(v) => {
            sink.report_num(a.to_bytes(), num_reason(a.to_bytes()));
            v
        }
        sys::UintParse::Nothing => {
            sink.report_num(a.to_bytes(), num_reason(a.to_bytes()));
            0
        }
    }
}

/// The next argument parsed as a floating-point number, with bash error
/// reporting. A missing argument is `0.0` with no error.
pub(super) fn next_float(rest: &mut &[&CStr], sink: &mut Sink) -> f64 {
    let Some(a) = next_arg(rest) else {
        return 0.0;
    };
    let p = to_shortcstr(a).parse_float();
    if p.consumed == 0 || p.consumed < a.to_bytes().len() {
        // Bash prints the parsed prefix (0.0 when nothing parsed) on a
        // trailing-junk error, like the integer conversions.
        sink.report_num(a.to_bytes(), "invalid number");
        p.value
    } else if p.range {
        sink.report_num(a.to_bytes(), "Numerical result out of range");
        p.value
    } else {
        p.value
    }
}

/// The bash numeric-error message, chosen from the raw argument bytes.
fn num_reason(bytes: &[u8]) -> &'static str {
    if bytes.first() == Some(&b'0') {
        match bytes.get(1) {
            Some(c) if c.is_ascii_digit() => "invalid octal number",
            Some(&b'x') => "invalid hex number",
            _ => "invalid number",
        }
    } else {
        "invalid number"
    }
}

fn to_shortcstr(a: &CStr) -> ShortCStr {
    ShortCStr::from_cstr(a)
}
