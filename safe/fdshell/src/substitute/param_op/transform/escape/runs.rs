//! The numeric runs of the `@E` expansion: the octal and hex runners and the
//! codepoint encoder. Measured on bash 5.3.20 — octal takes up to three digits,
//! `\x` up to two hex digits, `\u` up to four and `\U` up to eight, the codepoint
//! encoded as UTF-8 extended past the BMP the way bash answers it (the smallest
//! width whose value bits hold it; nothing at all past six bytes' range). An
//! escape that answers NUL truncates the whole result — bash's C string drops
//! it — which the caller reads as the stop bit.

// mutants: -C --lib -C --test -C transform -- -E 'test(/^substitute::/) | binary(transform)'

use alloc::vec::Vec;

/// `\x`: up to `max` hex digits as one byte; no digit keeps the escape unknown.
pub(super) fn hex_run(bytes: &[u8], i: usize, out: &mut Vec<u8>, max: usize) -> (usize, bool) {
    let (value, j) = hex_digits(bytes, i + 2, max);
    let Some(v) = value else {
        out.push(b'\\');
        return (i + 1, false);
    };
    if v == 0 {
        return (j, true);
    }
    out.push(v as u8);
    (j, false)
}

/// `\u` / `\U`: up to `max` hex digits as a codepoint, encoded as UTF-8.
pub(super) fn cp_run(bytes: &[u8], i: usize, out: &mut Vec<u8>, max: usize) -> (usize, bool) {
    let (value, j) = hex_digits(bytes, i + 2, max);
    let Some(cp) = value else {
        out.push(b'\\');
        return (i + 1, false);
    };
    if cp == 0 || cp > 0x7fff_ffff {
        return (j, true);
    }
    push_cp(out, cp);
    (j, false)
}

/// The octal run: up to three digits as one byte; a zero answer truncates.
pub(super) fn octal_run(bytes: &[u8], i: usize, out: &mut Vec<u8>) -> (usize, bool) {
    let mut value = 0u32;
    let mut digits = 0;
    let mut j = i + 1;
    while digits < 3 {
        let Some(d) = bytes.get(j).copied().and_then(octal_digit) else {
            break;
        };
        value = value * 8 + u32::from(d);
        digits += 1;
        j += 1;
    }
    if value == 0 {
        return (j, true);
    }
    out.push(value as u8);
    (j, false)
}

/// Up to `max` hex digits as one number; `None` is no digit at all.
fn hex_digits(bytes: &[u8], start: usize, max: usize) -> (Option<u32>, usize) {
    let mut value = 0u32;
    let mut digits = 0;
    let mut j = start;
    while digits < max {
        let Some(d) = bytes.get(j).copied().and_then(hex_digit) else {
            break;
        };
        value = value * 16 + u32::from(d);
        digits += 1;
        j += 1;
    }
    ((digits > 0).then_some(value), j)
}

/// The codepoint as UTF-8 at the smallest width that holds it: five bytes to
/// 0x3FFFFF, six to 0x7FFFFFFF, nothing past that (the measured empty). The
/// base and the value bits are disjoint, so the composition is `+` — the
/// `+`→`-`/`*`/`/` mutants move the head and die on the exact-encoding rows
/// (LESSONS: "`|` on disjoint bit flags produces equivalent mutants").
fn push_cp(out: &mut Vec<u8>, cp: u32) {
    let (base, mask, len) = if cp < 0x80 {
        (0x00u8, 0x7f, 1usize)
    } else if cp < 0x800 {
        (0xc0, 0x1f, 2)
    } else if cp < 0x1_0000 {
        (0xe0, 0x0f, 3)
    } else if cp < 0x20_0000 {
        (0xf0, 0x07, 4)
    } else if cp < 0x400_0000 {
        (0xf8, 0x03, 5)
    } else {
        (0xfc, 0x01, 6)
    };
    let mut shift = 6 * (len - 1);
    out.push(base + ((cp >> shift) & mask) as u8);
    while shift > 0 {
        shift -= 6;
        out.push(0x80 + ((cp >> shift) & 0x3f) as u8);
    }
}

fn octal_digit(c: u8) -> Option<u8> {
    let d = c.checked_sub(b'0')?;
    (d <= 7).then_some(d)
}

fn hex_digit(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}
