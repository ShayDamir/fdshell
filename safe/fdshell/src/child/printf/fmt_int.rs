// mutants: -C --lib -C --test -C printf -- -E 'test(/^child::printf::/) | binary(printf)'

//! Integer conversion rendering (`d i` signed, `u o x X` unsigned).

mod digits;
mod radix;

use alloc::vec::Vec;

use super::fmt_field::pad;
use super::spec::Fmt;
use digits::{decimal, precision, slice};

/// Render a signed integer conversion (`d`/`i`, the value already parsed).
pub(super) fn render_signed(value: i64, fmt: &Fmt, out: &mut Vec<u8>) {
    let (buf, start) = decimal(value.unsigned_abs());
    let (count, fill) = precision(
        buf.len() - start,
        buf.len() - start,
        value.unsigned_abs(),
        fmt,
    );
    let digits = slice(&buf, start, count);
    let sign = if value < 0 {
        "-"
    } else if fmt.plus {
        "+"
    } else if fmt.space {
        " "
    } else {
        ""
    };
    field(sign.as_bytes(), &[], digits, fill, fmt, out);
}

/// Render an unsigned integer conversion (`u`/`o`/`x`/`X`, the value parsed as
/// a full `u64`). The decimal digits are this file's, the radix ones are
/// `fmt_int/radix.rs`.
pub(super) fn render_unsigned(value: u64, fmt: &Fmt, out: &mut Vec<u8>) {
    match fmt.conv {
        b'u' => {
            let (buf, start) = decimal(value);
            let (count, fill) = precision(buf.len() - start, buf.len() - start, value, fmt);
            field(b"", &[], slice(&buf, start, count), fill, fmt, out);
        }
        b'o' => radix::octal(value, fmt, out),
        b'x' => radix::hex(value, false, fmt, out),
        b'X' => radix::hex(value, true, fmt, out),
        // The dispatcher only calls this for unsigned conversions.
        _ => {}
    }
}

/// Pad the rendered field to the specifier: the `0` flag only pads when no
/// precision was given, and an unset width is 0. `extra` (a radix prefix
/// such as `0x`) is written before the precision fill, then `fill` zeros,
/// then `digits`.
pub(super) fn field(
    sign: &[u8],
    extra: &[u8],
    digits: &[u8],
    fill: usize,
    fmt: &Fmt,
    out: &mut Vec<u8>,
) {
    let core_len = extra.len() + fill + digits.len();
    pad(
        fmt.left,
        fmt.zero && fmt.precision.is_none(),
        fmt.width.unwrap_or(0),
        sign,
        core_len,
        |out| {
            out.extend_from_slice(extra);
            for _ in 0..fill {
                out.push(b'0');
            }
            out.extend_from_slice(digits);
        },
        out,
    );
}
