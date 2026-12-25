// mutants: -C --lib -C --test -C printf -- -E 'test(/^child::printf::/) | binary(printf)'

//! The radix renderers of the integer conversions: `o` (octal, the `#` flag
//! prefixes a `0`) and `x`/`X` (hex, the `#` flag prefixes `0x`/`0X`, the case
//! of the prefix following the conversion letter). The precision rule is the
//! shared one, `super::precision`; the octal `0` is inserted **before** it
//! and the `0x` prefix **after** it, so the zeros land between the prefix
//! and the digits for hex and after the `0` for octal.

use alloc::vec::Vec;

use super::{Fmt, field, precision, slice};

pub(super) fn octal(value: u64, fmt: &Fmt, out: &mut Vec<u8>) {
    let (buf, start) = octal_digits(value);
    // The `#` zero counts toward the precision (it is inserted before the
    // fill), so it is an `extra` the precision sees — as `field` writes it
    // before the fill zeros.
    let extra: &[u8] = if fmt.alt && value != 0 { b"0" } else { b"" };
    let (count, fill) = precision(
        buf.len() - start,
        buf.len() - start + extra.len(),
        value,
        fmt,
    );
    field(b"", extra, slice(&buf, start, count), fill, fmt, out);
}

pub(super) fn hex(value: u64, upper: bool, fmt: &Fmt, out: &mut Vec<u8>) {
    let (buf, start) = hex_digits(value, upper);
    let (count, fill) = precision(buf.len() - start, buf.len() - start, value, fmt);
    let extra: &[u8] = if fmt.alt && value != 0 {
        if upper { b"0X" } else { b"0x" }
    } else {
        b""
    };
    field(b"", extra, slice(&buf, start, count), fill, fmt, out);
}

/// Octal digits of `value` (most significant first) in a stack buffer;
/// the digits are `buf[start..]`, `start` returned alongside.
fn octal_digits(value: u64) -> ([u8; 22], usize) {
    let mut buf = [0u8; 22];
    let mut i = buf.len();
    let mut v = value;
    loop {
        i -= 1;
        if let Some(slot) = buf.get_mut(i) {
            *slot = b'0' + (v % 8) as u8;
        }
        v /= 8;
        if v == 0 {
            break;
        }
    }
    (buf, i)
}

/// Hex digits of `value` (most significant first) in a stack buffer;
/// the digits are `buf[start..]`, `start` returned alongside.
fn hex_digits(value: u64, upper: bool) -> ([u8; 16], usize) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut buf = [0u8; 16];
    let mut i = buf.len();
    let mut v = value;
    loop {
        i -= 1;
        if let Some(d) = HEX.get((v & 0xF) as usize)
            && let Some(slot) = buf.get_mut(i)
        {
            *slot = if upper { d.to_ascii_uppercase() } else { *d };
        }
        v >>= 4;
        if v == 0 {
            break;
        }
    }
    (buf, i)
}
