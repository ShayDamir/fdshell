//! The byte rules of the `@Q` quoting: the UTF-8 sequence validator, the
//! codepoint printability rule (the host's `iswprint` measured on this box —
//! C0/C1 controls, surrogates, Zl/Zp and noncharacters are not printable, the
//! unassigned gaps stay printable here, a pinned divergence), and the per-byte
//! escape forms of the `$'…'` wrapper.

// mutants: -C --lib -C --test -C transform -- -E 'test(/^substitute::/) | binary(transform)'

use alloc::vec::Vec;

/// The UTF-8 sequence at `i`: its length and codepoint, `None` when the lead
/// byte or any continuation byte is out of range (an overlong lead, a stray
/// continuation, a truncated sequence, a surrogate's out-of-range second byte).
pub(super) fn utf8_at(bytes: &[u8], i: usize) -> Option<(usize, u32)> {
    let lead = *bytes.get(i)?;
    let (len, lo1, hi1) = match lead {
        0xc2..=0xdf => (2usize, 0x80u8, 0xbfu8),
        0xe0 => (3, 0xa0, 0xbf),
        0xe1..=0xec => (3, 0x80, 0xbf),
        0xed => (3, 0x80, 0x9f),
        0xee..=0xef => (3, 0x80, 0xbf),
        0xf0 => (4, 0x90, 0xbf),
        0xf1..=0xf3 => (4, 0x80, 0xbf),
        0xf4 => (4, 0x80, 0x8f),
        _ => return None,
    };
    let mut cp = u32::from(lead & (0x7f >> len));
    for j in 1..len {
        let c = *bytes.get(i + j)?;
        let (lo, hi) = if j == 1 { (lo1, hi1) } else { (0x80, 0xbf) };
        if !(lo..=hi).contains(&c) {
            return None;
        }
        cp = (cp << 6) + u32::from(c & 0x3f);
    }
    Some((len, cp))
}

/// The codepoint's printability — the measured `iswprint` rule: C0/C1 controls,
/// surrogates, the two line separators and the noncharacters are not printable.
pub(super) fn printable(cp: u32) -> bool {
    !(cp <= 0x1f
        || (0x7f..=0x9f).contains(&cp)
        || (0xd800..=0xdfff).contains(&cp)
        || cp == 0x2028
        || cp == 0x2029
        || (0xfdd0..=0xfdef).contains(&cp)
        || matches!(cp & 0xffff, 0xfffe | 0xffff))
}

/// One control byte's `$'…'` escape: the named set, else 3-digit octal.
pub(super) fn control(out: &mut Vec<u8>, b: u8) {
    match b {
        0x07 => out.extend_from_slice(b"\\a"),
        0x08 => out.extend_from_slice(b"\\b"),
        0x09 => out.extend_from_slice(b"\\t"),
        0x0a => out.extend_from_slice(b"\\n"),
        0x0b => out.extend_from_slice(b"\\v"),
        0x0c => out.extend_from_slice(b"\\f"),
        0x0d => out.extend_from_slice(b"\\r"),
        0x1b => out.extend_from_slice(b"\\E"),
        _ => octal(out, b),
    }
}

/// The 3-digit octal escape of one byte: the digits are arithmetic, no table.
pub(super) fn octal(out: &mut Vec<u8>, b: u8) {
    out.push(b'\\');
    out.push(b'0' + (b >> 6));
    out.push(b'0' + ((b >> 3) & 7));
    out.push(b'0' + (b & 7));
}
