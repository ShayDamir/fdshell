#![allow(clippy::unwrap_used)]

use alloc::vec;
use alloc::vec::Vec;
use sys::ShortCStr;

use crate::mask::MaskBit;

use super::{push_byte, push_expanded};

/// A NUL byte answers with the error frame, not a silent drop.
#[test]
fn push_byte_rejects_a_nul_byte() {
    let mut out = ShortCStr::new();
    let mut mask = Vec::new();
    assert!(push_byte(&mut out, &mut mask, 0, false).is_err());
    assert!(out.is_empty());
    assert!(mask.is_empty());
}

/// The quoted flag reaches the mask: an expanded append marks every byte
/// quoted when asked.
#[test]
fn push_expanded_marks_quoted_bytes() {
    let mut out = ShortCStr::new();
    let mut mask = Vec::new();
    push_expanded(&mut out, &mut mask, b"abc", true).unwrap();
    assert_eq!(mask, vec![MaskBit::Quoted; 3]);
    push_expanded(&mut out, &mut mask, b"d", false).unwrap();
    assert_eq!(mask.get(3), Some(&MaskBit::Unquoted));
}
