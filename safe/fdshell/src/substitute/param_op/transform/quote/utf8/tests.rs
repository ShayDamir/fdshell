#![allow(clippy::unwrap_used)]

//! Boundary pins for the `@Q` byte rules (task #888): every lead class's
//! first-continuation window edge, the generic continuation band, and the
//! printability bands' edges — the rows the gamma survivors named.

use alloc::vec;
use alloc::vec::Vec;

use super::{control, octal, printable, utf8_at};

fn at(bytes: &[u8], i: usize) -> Option<(usize, u32)> {
    utf8_at(bytes, i)
}

fn seq(lead: u8, first: u8) -> Vec<u8> {
    let len = if lead < 0xe0 {
        2
    } else if lead < 0xf0 {
        3
    } else {
        4
    };
    let mut bytes = vec![lead, first];
    bytes.resize(len, 0x80);
    bytes
}

fn first_window(lead: u8, lo: u8, hi: u8) {
    // Just below the window, at its low edge, at its high edge, just above.
    assert_eq!(at(&seq(lead, 0x01), 0), None, "lead {lead:#x} cont 0x01");
    assert_eq!(at(&seq(lead, 0x7f), 0), None, "lead {lead:#x} cont 0x7f");
    assert!(
        at(&seq(lead, lo), 0).is_some(),
        "lead {lead:#x} cont {lo:#x}"
    );
    assert!(
        at(&seq(lead, hi), 0).is_some(),
        "lead {lead:#x} cont {hi:#x}"
    );
    assert_eq!(
        at(&seq(lead, hi + 1), 0),
        None,
        "lead {lead:#x} cont {hi:#x}+1"
    );
}

#[test]
fn two_byte_leads_hit_both_window_edges() {
    first_window(0xc2, 0x80, 0xbf);
    first_window(0xdf, 0x80, 0xbf);
    assert_eq!(at(&[0xc2, 0x80], 0), Some((2, 0x80)));
    assert_eq!(at(&[0xdf, 0xbf], 0), Some((2, 0x7ff)));
    // Overlong leads and stray continuations start no sequence.
    assert_eq!(at(&[0xc0, 0x80], 0), None);
    assert_eq!(at(&[0xc1, 0xbf], 0), None);
    assert_eq!(at(&[0x80], 0), None);
    assert_eq!(at(&[0xbf], 0), None);
    assert_eq!(at(&[0x7f], 0), None);
    assert_eq!(at(&[], 0), None);
    assert_eq!(at(&[0x41], 1), None);
    assert_eq!(at(&[0x41, 0xc2, 0x80], 1), Some((2, 0x80)));
}

#[test]
fn three_byte_leads_hit_the_first_continuation_window() {
    first_window(0xe0, 0xa0, 0xbf);
    first_window(0xed, 0x80, 0x9f);
    first_window(0xef, 0x80, 0xbf);
    // The `j == 1` window is the lead's own, not the generic band: 0x9f is
    // below the 0xe0 window and 0xa0 above the 0xed (surrogate) window.
    assert_eq!(at(&[0xe0, 0x9f, 0x80], 0), None);
    assert_eq!(at(&[0xed, 0xa0, 0x80], 0), None);
    assert_eq!(at(&[0xe0, 0xa0, 0x80], 0), Some((3, 0x800)));
    assert_eq!(at(&[0xed, 0x9f, 0xbf], 0), Some((3, 0xd7ff)));
}

#[test]
fn generic_continuation_bands_hit_both_edges() {
    // Later continuations use the generic 0x80..=0xbf band on every lead.
    assert_eq!(at(&[0xe1, 0x80, 0x7f], 0), None);
    assert_eq!(at(&[0xe1, 0x80, 0x80], 0), Some((3, 0x1000)));
    assert_eq!(at(&[0xe1, 0x80, 0xbf], 0), Some((3, 0x103f)));
    assert_eq!(at(&[0xe1, 0x80, 0xc0], 0), None);
    assert_eq!(at(&[0xe1, 0x80, 0x01], 0), None);
    assert_eq!(at(&[0xf1, 0x80, 0x80, 0x7f], 0), None);
    assert_eq!(at(&[0xf1, 0x80, 0x80, 0xc0], 0), None);
    assert_eq!(at(&[0xf1, 0xbf, 0xbf, 0xbf], 0), Some((4, 0x7ffff)));
    assert_eq!(at(&[0xf0, 0x9f, 0x98, 0x80], 0), Some((4, 0x1f600)));
}

#[test]
fn four_byte_leads_hit_the_first_continuation_window() {
    first_window(0xf0, 0x90, 0xbf);
    first_window(0xf4, 0x80, 0x8f);
    assert_eq!(at(&[0xf0, 0x90, 0x80, 0x80], 0), Some((4, 0x10000)));
    assert_eq!(at(&[0xf4, 0x8f, 0xbf, 0xbf], 0), Some((4, 0x10ffff)));
    assert_eq!(at(&[0xf5, 0x80, 0x80, 0x80], 0), None);
    assert_eq!(at(&[0xff], 0), None);
}

#[test]
fn truncated_sequences_are_none() {
    assert_eq!(at(&[0xc2], 0), None);
    assert_eq!(at(&[0xe1, 0x80], 0), None);
    assert_eq!(at(&[0xf1, 0x80, 0x80], 0), None);
}

#[test]
fn printable_rule_hits_every_band_edge() {
    for cp in [
        0x00, 0x1f, 0x7f, 0x80, 0x9f, 0xd800, 0xdfff, 0x2028, 0x2029, 0xfdd0, 0xfdef, 0xfffe,
        0xffff, 0x1fffe, 0x2fffe, 0x10fffe, 0x1ffff,
    ] {
        assert!(!printable(cp), "{cp:#x} not printable");
    }
    for cp in [
        0x20, 0x7e, 0xa0, 0xd7ff, 0xe000, 0x2027, 0x202a, 0xfdcf, 0xfdf0, 0xfffd, 0x1fffd, 0x110000,
    ] {
        assert!(printable(cp), "{cp:#x} printable");
    }
}

#[test]
fn control_and_octal_cover_named_and_digit_bands() {
    let mut out = Vec::new();
    for (b, want) in [
        (0x07u8, b"\\a".as_slice()),
        (0x08, b"\\b"),
        (0x09, b"\\t"),
        (0x0a, b"\\n"),
        (0x0b, b"\\v"),
        (0x0c, b"\\f"),
        (0x0d, b"\\r"),
        (0x1b, b"\\E"),
    ] {
        out.clear();
        control(&mut out, b);
        assert_eq!(out, want, "control {b:#x}");
    }
    for (b, want) in [
        (0x00u8, b"\\000".as_slice()),
        (0x01, b"\\001"),
        (0x1f, b"\\037"),
        (0x7f, b"\\177"),
        (0x80, b"\\200"),
        (0xff, b"\\377"),
        (0x41, b"\\101"),
    ] {
        out.clear();
        control(&mut out, b);
        assert_eq!(out, want, "octal {b:#x}");
    }
    out.clear();
    octal(&mut out, 0x2a);
    assert_eq!(out, b"\\052");
}
