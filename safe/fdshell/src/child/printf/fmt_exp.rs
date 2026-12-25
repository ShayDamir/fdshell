// mutants: -C --lib -C --test -C printf -- -E 'test(/^child::printf::/) | binary(printf)'

//! The `%e` rendering helpers shared by the `e`/`E` and `g`/`G` formatters.

use alloc::vec::Vec;
use core::fmt::Write as _;

use super::fmt_field::{SliceWriter, VecWriter};

/// `d.dddde±dd`: format the magnitude in Rust's `%e` form, then normalise the
/// exponent to the signed, at-least-two-digit glibc style; `%E` upper-cases
/// the `e`. Appends to `out`.
pub(super) fn exponent(v: f64, prec: usize, upper: bool, out: &mut Vec<u8>) {
    let mut scratch = Vec::new();
    let _ = write!(&mut VecWriter::new(&mut scratch), "{:.prec$e}", v.abs());
    if let Some((mantissa, e)) = split_e(&scratch) {
        out.extend_from_slice(mantissa);
        out.push(if upper { b'E' } else { b'e' });
        out.push(if e < 0 { b'-' } else { b'+' });
        push_exp(out, e.unsigned_abs());
    } else {
        // Unreachable for a Rust `%e` rendering; keep the bytes as-is.
        out.extend_from_slice(&scratch);
    }
}

/// The exponent as at least two decimal digits (no sign).
fn push_exp(out: &mut Vec<u8>, mut e: u32) {
    let mut buf = [0u8; 10];
    let mut i = buf.len();
    loop {
        i -= 1;
        if let Some(slot) = buf.get_mut(i) {
            *slot = b'0' + (e % 10) as u8;
        }
        e /= 10;
        if e == 0 {
            break;
        }
    }
    let digits = buf.get(i..).unwrap_or(&[]);
    if digits.len() < 2 {
        out.push(b'0');
    }
    out.extend_from_slice(digits);
}

/// Split a Rust `%e` rendering into its mantissa and base-10 exponent.
pub(super) fn split_e(s: &[u8]) -> Option<(&[u8], i32)> {
    let e_pos = s.iter().position(|&c| c == b'e')?;
    let mantissa = s.get(..e_pos)?;
    let e: i32 = core::str::from_utf8(s.get(e_pos + 1..)?)
        .ok()?
        .parse()
        .ok()?;
    Some((mantissa, e))
}

/// The base-10 exponent of `v` (the `E` in `d.ddd × 10^E`), from a full-
/// precision `%e` rendering so the mantissa cannot round across a power of 10.
pub(super) fn exp10(v: f64) -> i32 {
    if v == 0.0 {
        return 0;
    }
    let mut buf = [0u8; 32];
    let mut writer = SliceWriter::new(&mut buf);
    let _ = write!(&mut writer, "{:.17e}", v.abs());
    split_e(writer.as_slice()).map(|(_, e)| e).unwrap_or(0)
}
