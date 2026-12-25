// mutants: -C --lib -C --test -C printf -- -E 'test(/^child::printf::/) | binary(printf)'

//! Digit generation and the precision rule shared by the integer renderers.

use super::super::spec::Fmt;

/// The `count` digits starting at `start` in a reversed-digit stack buffer.
pub(super) fn slice(buf: &[u8], start: usize, count: usize) -> &[u8] {
    buf.get(start..start + count).unwrap_or(&[])
}

/// Decimal digits of `value` (most significant first) in a stack buffer;
/// the digits are `buf[start..]`, `start` returned alongside.
pub(super) fn decimal(value: u64) -> ([u8; 20], usize) {
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    let mut v = value;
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
    (buf, i)
}

/// The precision rule: `(digit count, zero fill)`. The fill is measured
/// against `counted_len` (the digit run plus any leading `0` an alt flag
/// inserts, which counts toward the precision); the digit count is
/// `natural_len`. A zero value with an explicit precision of `0` renders no
/// digits. Owned here and shared with the radix renderers
/// (`fmt_int/radix.rs`), so the precision rule has exactly one owner.
pub(super) fn precision(
    natural_len: usize,
    counted_len: usize,
    value: u64,
    fmt: &Fmt,
) -> (usize, usize) {
    let Some(p) = fmt.precision else {
        return (natural_len, 0);
    };
    if value == 0 && p == 0 {
        return (0, 0);
    }
    (natural_len, p.saturating_sub(counted_len))
}
