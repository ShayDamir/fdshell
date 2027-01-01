#![allow(clippy::unwrap_used)]
extern crate std;

use alloc::sync::Arc;

use super::{ExportedCStr, ShortCStr, ShortCStrError};
use crate::shortcstr::InlineSize;

fn inline(data: &[u8]) -> ShortCStr {
    let len = InlineSize::try_from_u8(data.len() as u8).unwrap();
    let mut buf = [0u8; 30];
    if let Some(slot) = buf.get_mut(..data.len()) {
        slot.copy_from_slice(data);
    }
    ShortCStr::Inline { len, buf }
}

fn arc(data: &[u8], offset: usize, length: usize) -> ShortCStr {
    ShortCStr::Arc {
        arc: Arc::new(data.to_vec()),
        offset,
        length,
    }
}

fn bad(result: Result<(), ShortCStrError>) {
    assert!(matches!(result, Err(ShortCStrError::BadState)));
}

#[test]
fn verify_inline_empty_and_max() {
    assert!(inline(b"").verify().is_ok());
    assert!(inline(b"123456789012345678901234567890").verify().is_ok());
}

#[test]
fn verify_inline_interior_nul() {
    bad(inline(b"a\0b").verify());
}

#[test]
fn verify_static_whole_tail_and_non_tail() {
    assert!(ShortCStr::from(c"hello world").verify().is_ok());
    let tail = ShortCStr::from(c"hello world").get(6..).unwrap();
    assert!(tail.verify().is_ok());
    assert!(ShortCStr::Static(c"hello world", 0, 5).verify().is_ok());
}

#[test]
fn verify_static_past_end() {
    bad(ShortCStr::Static(c"hello", 0, 100).verify());
}

#[test]
fn verify_static_offset_overflow() {
    bad(ShortCStr::Static(c"hello", usize::MAX, 1).verify());
}

#[test]
fn verify_arc_offset_view() {
    assert!(arc(b"hello world", 6, 5).verify().is_ok());
    assert!(
        ShortCStr::from_slice(b"1234567890123456789012345678901")
            .unwrap()
            .verify()
            .is_ok()
    );
}

#[test]
fn verify_arc_past_end_and_overflow() {
    bad(arc(b"hi", 0, 100).verify());
    bad(arc(b"hi", 100, 1).verify());
    bad(arc(b"hi", usize::MAX, 1).verify());
    bad(arc(b"hi", 0, usize::MAX).verify());
}

#[test]
fn verify_arc_interior_nul() {
    bad(arc(b"a\0b", 0, 3).verify());
}

#[test]
fn exported_verify_and_try_as_ref_ok() {
    let exported: ExportedCStr = ShortCStr::from(c"hello").into();
    assert!(exported.verify().is_ok());
    assert_eq!(exported.try_as_ref().unwrap().to_bytes(), b"hello");
    let exported: ExportedCStr = inline(b"").into();
    assert!(exported.verify().is_ok());
    assert_eq!(exported.try_as_ref().unwrap().to_bytes(), b"");
    let exported: ExportedCStr = arc(b"hello world", 6, 5).into();
    assert_eq!(exported.try_as_ref().unwrap().to_bytes(), b"world");
}

#[test]
fn exported_try_as_ref_static_tail() {
    let exported: ExportedCStr = ShortCStr::from(c"hello world").get(6..).unwrap().into();
    assert_eq!(exported.try_as_ref().unwrap().to_bytes(), b"world");
}

#[test]
fn exported_verify_missing_trailing_nul() {
    bad(ExportedCStr(inline(b"a")).verify());
    bad(ExportedCStr(arc(b"ab", 0, 2)).verify());
}

#[test]
fn exported_verify_interior_nul_before_last() {
    bad(ExportedCStr(inline(b"a\0\0")).verify());
    bad(ExportedCStr(arc(b"a\0b\0", 0, 4)).verify());
}

#[test]
fn exported_try_as_ref_missing_nul_is_bad_state() {
    assert!(matches!(
        ExportedCStr(inline(b"a")).try_as_ref(),
        Err(ShortCStrError::BadState)
    ));
}

#[test]
fn exported_try_as_ref_out_of_bounds_is_bad_state() {
    assert!(matches!(
        ExportedCStr(arc(b"hi", 0, 100)).try_as_ref(),
        Err(ShortCStrError::BadState)
    ));
}

#[test]
fn exported_verify_non_tail_static_is_bad_state() {
    bad(ExportedCStr(ShortCStr::Static(c"hello world", 0, 5)).verify());
}

#[test]
fn as_ref_panics_instead_of_undefined_behaviour_on_bad_state() {
    let exported = ExportedCStr(inline(b"a"));
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _cstr: &core::ffi::CStr = exported.as_ref();
    }));
    assert!(outcome.is_err());
}
