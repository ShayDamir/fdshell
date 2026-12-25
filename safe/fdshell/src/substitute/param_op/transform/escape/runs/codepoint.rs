// mutants: -C --lib -C --test -C transform -- -E 'test(/^substitute::/) | binary(transform)'

//! The codepoint encoder of the `@E` expansion: UTF-8 at the smallest width
//! that holds the value (measured on bash 5.3.20, [`super`]’s header).

use alloc::vec::Vec;

/// The codepoint as UTF-8 at the smallest width that holds it: five bytes to
/// 0x3FFFFF, six to 0x7FFFFFFF, nothing past that (the measured empty). The
/// base and the value bits are disjoint, so the composition is `+` — the
/// `+`→`-`/`*`/`/` mutants move the head and die on the exact-encoding rows
/// (LESSONS: "`|` on disjoint bit flags produces equivalent mutants").
pub(super) fn push_cp(out: &mut Vec<u8>, cp: u32) {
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
    out.push(base + ((cp >> (6 * (len - 1))) & mask) as u8);
    for shift in (0..len - 1).rev().map(|k| 6 * k) {
        out.push(0x80 + ((cp >> shift) & 0x3f) as u8);
    }
}
