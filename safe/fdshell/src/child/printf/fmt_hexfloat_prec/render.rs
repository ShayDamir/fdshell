// mutants: -C --lib -C --test -C printf -- -E 'test(/^child::printf::/) | binary(printf)'

//! Assembling `0xH.fracp±exp` from the significand parts.

use alloc::vec::Vec;

use super::hexdigit;

/// Assemble `0xH.fracp±exp` (uppercase for `A`) from the significand parts,
/// appended to `out`.
pub fn format_mantissa(h: u8, digits: &[u8], exp2: i32, upper: bool, out: &mut Vec<u8>) {
    out.extend_from_slice(if upper { b"0X" } else { b"0x" });
    if let Some(c) = hexdigit(h, upper) {
        out.push(c as u8);
    }
    if !digits.is_empty() {
        out.push(b'.');
        for &d in digits {
            if let Some(c) = hexdigit(d, upper) {
                out.push(c as u8);
            }
        }
    }
    out.push(if upper { b'P' } else { b'p' });
    out.push(if exp2 >= 0 { b'+' } else { b'-' });
    push_decimal(out, exp2.unsigned_abs() as u64);
}

/// The decimal digits of `value` (most significant first), pushed directly.
fn push_decimal(out: &mut Vec<u8>, mut value: u64) {
    let mut buf = [0u8; 10];
    let mut i = buf.len();
    loop {
        i -= 1;
        if let Some(slot) = buf.get_mut(i) {
            *slot = b'0' + (value % 10) as u8;
        }
        value /= 10;
        if value == 0 {
            break;
        }
    }
    out.extend_from_slice(buf.get(i..).unwrap_or(&[]));
}

/// The length `format_mantissa` appends for these parts, so `pad` can size
/// the field before the body is written.
pub fn mantissa_len(h: u8, digits: &[u8], exp2: i32, upper: bool) -> usize {
    let mut len = 2 + usize::from(hexdigit(h, upper).is_some());
    if !digits.is_empty() {
        len += 1 + digits
            .iter()
            .filter(|&&d| hexdigit(d, upper).is_some())
            .count();
    }
    len + 1 + 1 + decimal_len(exp2.unsigned_abs() as u64)
}

fn decimal_len(mut value: u64) -> usize {
    let mut len = 1;
    while value >= 10 {
        value /= 10;
        len += 1;
    }
    len
}
