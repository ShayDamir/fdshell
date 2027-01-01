#![allow(clippy::unwrap_used)]
#![cfg_attr(test, allow(clippy::indexing_slicing))]

use core::ffi::CStr;
use std::ffi::CString;
use std::sync::Arc;
use std::vec::Vec;
use sys::shortcstr::InlineSize;
use sys::{ShortCStr, ShortCStrError};

/// A long (≥100 byte) static CStr for subslicing tests.
const LONG: &CStr = c"The quick brown fox jumps over the lazy dog. \
    Pack my box with five dozen liquor jugs. \
    How vexingly quick daft zebras jump!";

// --- from_vec boundaries ---

#[test]
fn from_vec_empty() {
    let s = ShortCStr::new();
    assert!(s.is_empty());
}

#[test]
fn from_vec_inline_max() {
    let bytes = b"123456789012345678901234567890"; // 30 bytes
    assert_eq!(bytes.len(), 30);
    let s = ShortCStr::from_vec(bytes.to_vec()).unwrap();
    assert_eq!(s.as_bytes().unwrap(), bytes);
}

#[test]
fn from_vec_first_rc() {
    let bytes = b"1234567890123456789012345678901"; // 31 bytes
    assert_eq!(bytes.len(), 31);
    let s = ShortCStr::from_vec(bytes.to_vec()).unwrap();
    assert_eq!(s.as_bytes().unwrap(), bytes);
}

#[test]
fn from_vec_interior_nul() {
    let result = ShortCStr::from_vec(b"ab\0cd".to_vec());
    assert!(result.is_err());
}

// --- from_slice boundaries ---

#[test]
fn from_slice_empty() {
    let s = ShortCStr::from_slice(b"").unwrap();
    assert!(s.is_empty());
}

#[test]
fn from_slice_inline_max() {
    let bytes = b"123456789012345678901234567890"; // 30 bytes
    assert_eq!(bytes.len(), 30);
    let s = ShortCStr::from_slice(bytes).unwrap();
    assert_eq!(s.as_bytes().unwrap(), bytes);
}

#[test]
fn from_slice_first_rc() {
    let bytes = b"1234567890123456789012345678901"; // 31 bytes
    assert_eq!(bytes.len(), 31);
    let s = ShortCStr::from_slice(bytes).unwrap();
    assert_eq!(s.as_bytes().unwrap(), bytes);
}

#[test]
fn from_slice_interior_nul() {
    let result = ShortCStr::from_slice(b"ab\0cd");
    assert!(matches!(result, Err(ShortCStrError::NulByte)));
}

// --- from_cstr (runtime, non-static) ---

#[test]
fn from_cstr_empty() {
    let c = CString::new("").unwrap();
    let s = ShortCStr::from_cstr(c.as_c_str());
    assert!(s.is_empty());
}

#[test]
fn from_cstr_short() {
    let c = CString::new("hello").unwrap();
    let s = ShortCStr::from_cstr(c.as_c_str());
    assert_eq!(s.as_bytes().unwrap(), b"hello");
}

#[test]
fn from_cstr_inline_max() {
    let bytes = b"123456789012345678901234567890"; // 30 bytes
    assert_eq!(bytes.len(), 30);
    let c = CString::new(bytes).unwrap();
    let s = ShortCStr::from_cstr(c.as_c_str());
    assert_eq!(s.as_bytes().unwrap(), bytes);
}

#[test]
fn from_cstr_first_arc() {
    let bytes = b"1234567890123456789012345678901"; // 31 bytes
    assert_eq!(bytes.len(), 31);
    let c = CString::new(bytes).unwrap();
    let s = ShortCStr::from_cstr(c.as_c_str());
    assert_eq!(s.as_bytes().unwrap(), bytes);
}

#[test]
fn from_cstr_long_roundtrip() {
    let bytes = b"1234567890123456789012345678901234567890123456789012345678901234567890123456789012345678901234567890"; // 100 bytes
    assert_eq!(bytes.len(), 100);
    let c = CString::new(bytes).unwrap();
    let s = ShortCStr::from_cstr(c.as_c_str());
    assert_eq!(s.as_bytes().unwrap(), bytes);
    assert_eq!(s, ShortCStr::from_slice(bytes).unwrap());
}

#[test]
fn from_cstr_copies_source() {
    // The source `CString` is dropped before the assertion: a borrowed
    // (`Static`) view would dangle, so this pins the owned copy.
    let s = {
        let c = CString::new("hello world this is more than thirty bytes total").unwrap();
        ShortCStr::from_cstr(c.as_c_str())
    };
    assert_eq!(
        s.as_bytes().unwrap(),
        b"hello world this is more than thirty bytes total"
    );
}

// --- from_arc_range ---

#[test]
fn from_arc_range_empty() {
    let s = ShortCStr::from_arc_range(Arc::new(b"ab".to_vec()), 1..1).unwrap();
    assert!(s.is_empty());
    let s = ShortCStr::from_arc_range(Arc::new(Vec::new()), 0..0).unwrap();
    assert!(s.is_empty());
}

#[test]
fn from_arc_range_inline_max_from_middle_with_nuls_outside() {
    // 30 bytes from the middle; NULs before and after the view do not poison it.
    let mut buf = b"\0xx".to_vec();
    buf.extend_from_slice(b"123456789012345678901234567890");
    buf.extend_from_slice(b"\0yy\0");
    let s = ShortCStr::from_arc_range(Arc::new(buf), 3..33).unwrap();
    assert_eq!(s.as_bytes().unwrap(), b"123456789012345678901234567890");
}

#[test]
fn from_arc_range_first_rc() {
    let bytes = b"1234567890123456789012345678901"; // 31 bytes
    assert_eq!(bytes.len(), 31);
    let s = ShortCStr::from_arc_range(Arc::new(bytes.to_vec()), 0..31).unwrap();
    assert_eq!(s.as_bytes().unwrap(), bytes);
}

#[test]
fn from_arc_range_middle_of_long_buffer() {
    let raw = b"hello world this is a long string over thirty bytes, for sure";
    let s = ShortCStr::from_arc_range(Arc::new(raw.to_vec()), 6..40).unwrap();
    assert_eq!(s.as_bytes().unwrap(), &raw[6..40]);
}

#[test]
fn from_arc_range_nul_inside_view() {
    let result = ShortCStr::from_arc_range(Arc::new(b"ab\0cd".to_vec()), 0..5);
    assert!(matches!(result, Err(ShortCStrError::NulByte)));
    // A NUL just outside the view leaves it intact.
    let s = ShortCStr::from_arc_range(Arc::new(b"ab\0cd".to_vec()), 0..2).unwrap();
    assert_eq!(s.as_bytes().unwrap(), b"ab");
}

#[test]
fn from_arc_range_out_of_bounds() {
    assert!(matches!(
        ShortCStr::from_arc_range(Arc::new(b"ab".to_vec()), 0..3),
        Err(ShortCStrError::BadState)
    ));
    assert!(matches!(
        ShortCStr::from_arc_range(Arc::new(b"ab".to_vec()), 3..3),
        Err(ShortCStrError::BadState)
    ));
    assert!(matches!(
        ShortCStr::from_arc_range(
            Arc::new(b"ab".to_vec()),
            core::ops::Range { start: 2, end: 1 }
        ),
        Err(ShortCStrError::BadState)
    ));
}

// --- from_vec_range ---

#[test]
fn from_vec_range_inline_and_long() {
    let s = ShortCStr::from_vec_range(b"hello".to_vec(), 0..5).unwrap();
    assert_eq!(s.as_bytes().unwrap(), b"hello");
    let raw = b"hello world this is more than thirty bytes total";
    let s = ShortCStr::from_vec_range(raw.to_vec(), 0..raw.len()).unwrap();
    assert_eq!(s.as_bytes().unwrap(), raw);
}

#[test]
fn from_vec_range_nul_and_out_of_bounds() {
    assert!(matches!(
        ShortCStr::from_vec_range(b"ab\0cd".to_vec(), 0..5),
        Err(ShortCStrError::NulByte)
    ));
    assert!(matches!(
        ShortCStr::from_vec_range(b"ab".to_vec(), 0..3),
        Err(ShortCStrError::BadState)
    ));
}

// --- from_static ---

#[test]
fn from_static_empty() {
    let s = ShortCStr::from(c"");
    assert!(s.is_empty());
}

#[test]
fn from_static_single() {
    let s = ShortCStr::from(c"x");
    assert_eq!(s.as_bytes().unwrap(), b"x");
}

#[test]
fn from_static_long() {
    let s = ShortCStr::from(LONG);
    assert_eq!(s.as_bytes().unwrap(), LONG.to_bytes());
}

// --- get OOB ---

#[test]
fn get_oob_range_from() {
    let s = ShortCStr::from(c"hi");
    assert!(s.get(999..).is_none());
}

#[test]
fn get_oob_range() {
    let s = ShortCStr::from(c"hi");
    assert!(s.get(5..10).is_none());
}

// --- get zero-length ---

#[test]
fn get_zero_len_start() {
    let s = ShortCStr::from(c"hello");
    let sub = s.get(0..0).unwrap();
    assert!(sub.is_empty());
}

#[test]
fn get_zero_len_mid() {
    let s = ShortCStr::from(c"hello");
    let sub = s.get(3..3).unwrap();
    assert!(sub.is_empty());
}

// --- get preserves variant on tail ---

#[test]
fn get_full_static_preserves_variant() {
    let s = ShortCStr::from(LONG);
    let sub = s.get(..).unwrap();
    assert_eq!(sub.as_bytes().unwrap(), LONG.to_bytes());
}

#[test]
fn get_full_rc_preserves_variant() {
    let raw = b"hello world this is more than thirty bytes total";
    let s = ShortCStr::from_vec(raw.to_vec()).unwrap();
    let sub = s.get(..).unwrap();
    assert_eq!(sub.as_bytes().unwrap(), raw);
}

// --- existing subslice tests (ported) ---

#[test]
fn inline_subslice_tail() {
    let s = ShortCStr::from(c"hello world");
    let sub = s.get(6..11).unwrap();
    assert_eq!(sub.as_bytes().unwrap(), b"world");
}

#[test]
fn inline_subslice_mid() {
    let s = ShortCStr::from(c"hello world");
    let sub = s.get(1..5).unwrap();
    assert_eq!(sub.as_bytes().unwrap(), b"ello");
}

#[test]
fn static_tail_subslice() {
    let s = ShortCStr::from(LONG);
    let full = s.len();
    let sub = s.get(100..full).unwrap();
    assert_eq!(sub.as_bytes().unwrap(), &LONG.to_bytes()[100..full]);
}

#[test]
fn static_short_mid_subslice() {
    let s = ShortCStr::from(LONG);
    let sub = s.get(10..30).unwrap();
    assert_eq!(sub.as_bytes().unwrap(), &LONG.to_bytes()[10..30]);
}

#[test]
fn rc_tail_subslice() {
    let raw = b"hello world this is a long string over thirty bytes";
    let s = ShortCStr::from_vec(raw.to_vec()).unwrap();
    let full = s.len();
    let sub = s.get(10..full).unwrap();
    assert_eq!(sub.as_bytes().unwrap(), &raw[10..full]);
}

#[test]
fn rc_short_mid_subslice() {
    let s: ShortCStr = c"hello world this is more than thirty bytes total".into();
    let sub = s.get(6..20).unwrap();
    assert_eq!(sub.as_bytes().unwrap(), b"world this is ");
}

#[test]
fn static_long_non_tail() {
    let s = ShortCStr::from(LONG);
    let full = LONG.to_bytes();
    let sub = s.get(10..60).unwrap();
    assert_eq!(sub.as_bytes().unwrap(), &full[10..60]);
}

#[test]
fn rc_long_non_tail() {
    let raw = b"hello world this is a long string over thirty bytes for sure";
    let s = ShortCStr::from_vec(raw.to_vec()).unwrap();
    let sub = s.get(10..55).unwrap();
    assert_eq!(sub.as_bytes().unwrap(), &raw[10..55]);
}

// --- range type variants ---

#[test]
fn get_range_from() {
    let s = ShortCStr::from(c"hello world");
    let sub = s.get(6..).unwrap();
    assert_eq!(sub.as_bytes().unwrap(), b"world");
}

#[test]
fn get_range_to() {
    let s = ShortCStr::from(c"hello world");
    let sub = s.get(..5).unwrap();
    assert_eq!(sub.as_bytes().unwrap(), b"hello");
}

#[test]
fn get_range_full() {
    let s = ShortCStr::from(c"hello");
    let sub = s.get(..).unwrap();
    assert_eq!(sub.as_bytes().unwrap(), b"hello");
}

#[test]
fn get_range_inclusive() {
    let s = ShortCStr::from(c"hello world");
    let sub = s.get(0..=4).unwrap();
    assert_eq!(sub.as_bytes().unwrap(), b"hello");
}

#[test]
fn get_non_tail_range_from() {
    let s = ShortCStr::from(LONG);
    let sub = s.get(10..).unwrap();
    assert_eq!(sub.as_bytes().unwrap(), &LONG.to_bytes()[10..]);
}

#[test]
fn get_non_tail_range_to() {
    let s = ShortCStr::from(c"hello world");
    let sub = s.get(..3).unwrap();
    assert_eq!(sub.as_bytes().unwrap(), b"hel");
}

// --- ExportedCstr ---

#[test]
fn exported_cstr_matches_inline() {
    let s = ShortCStr::from(c"hello");
    assert_eq!(s.export().as_ref().to_bytes(), s.as_bytes().unwrap());
}

#[test]
fn exported_cstr_matches_static() {
    let s = ShortCStr::from(LONG);
    assert_eq!(s.export().as_ref().to_bytes(), s.as_bytes().unwrap());
}

#[test]
fn exported_cstr_matches_rc() {
    let s: ShortCStr = c"hello world this is more than thirty bytes total".into();
    assert_eq!(s.export().as_ref().to_bytes(), s.as_bytes().unwrap());
}

#[test]
fn exported_cstr_from_ref() {
    use sys::ExportedCStr;
    let s = ShortCStr::from(c"hello");
    assert_eq!(
        ExportedCStr::from(&s).as_ref().to_bytes(),
        s.as_bytes().unwrap()
    );
}

#[test]
fn exported_cstr_from_shortcstr() {
    use sys::ExportedCStr;
    let s = ShortCStr::from(c"hello");
    assert_eq!(ExportedCStr::from(s).as_ref().to_bytes(), b"hello");
}

// --- len / is_empty ---

#[test]
fn len_empty() {
    let s = ShortCStr::from(c"");
    assert_eq!(s.len(), 0);
    assert!(s.is_empty());
}

#[test]
fn len_variants() {
    let rc_bytes = b"hello world this is more than thirty bytes total";
    assert_eq!(ShortCStr::from(c"hi").len(), 2);
    assert_eq!(ShortCStr::from(c"hello").len(), 5);
    assert_eq!(ShortCStr::from(LONG).len(), LONG.to_bytes().len());
    let rc = ShortCStr::from_vec(rc_bytes.to_vec()).unwrap();
    assert_eq!(rc.len(), rc_bytes.len());
}

// --- is_shorter_than_span ---

/// The span test the parse layer used to own now lives on the type (task #545).
/// Every row is the row on which one mutation of `end - start > self.len()`
/// changes the answer, so each mutant has a row that kills it.
#[test]
fn span_longer_than_the_string() {
    let s = ShortCStr::from(c"ab");
    // `len == span`: kills `==`, `>=` and `-> true`. The `is_empty` half is the
    // `len()` side of the comparison, and it must answer on a non-empty string —
    // every other `is_empty` row here pins the empty answer only.
    assert!(!s.is_empty());
    assert!(!s.is_shorter_than_span(0, 2));
    // Longer than the string: kills `<` and `-> false`.
    assert!(s.is_shorter_than_span(0, 6));
    let s = ShortCStr::from(c"abcdef");
    // A non-zero `start`: kills `-` → `+` (the sum overshoots `len`).
    assert!(!s.is_shorter_than_span(4, 6));
    // Kills `-` → `/` (the quotient undershoots `len`).
    assert!(s.is_shorter_than_span(2, 10));
}

// --- Clone + PartialEq ---

#[test]
fn clone_equals_original() {
    for src in &[
        ShortCStr::from(c""),
        ShortCStr::from(c"hello"),
        ShortCStr::from(LONG),
        c"hello world this is more than thirty bytes total".into(),
    ] {
        assert_eq!(src.clone(), *src);
    }
}

#[test]
fn cross_variant_equal() {
    let a = ShortCStr::from(c"hello");
    let b: ShortCStr = c"hello".into();
    let c = ShortCStr::from(c"hello"); // Static variant
    assert_eq!(a, b);
    assert_eq!(a, c);
    assert_eq!(b, c);
}

#[test]
fn different_content_not_equal() {
    let a = ShortCStr::from(c"hello");
    let b = ShortCStr::from(c"world");
    assert_ne!(a, b);
}

// --- Hash consistency ---

#[test]
fn hash_consistent_across_variants() {
    use core::hash::{Hash, Hasher};
    let a = ShortCStr::from(c"hello");
    let b: ShortCStr = c"hello".into();
    let mut ha = std::collections::hash_map::DefaultHasher::new();
    let mut hb = std::collections::hash_map::DefaultHasher::new();
    a.hash(&mut ha);
    b.hash(&mut hb);
    assert_eq!(ha.finish(), hb.finish());
}

// --- cross-variant equality (from_static vs from_vec) ---

#[test]
fn static_equals_from_vec() {
    let s = ShortCStr::from(c"hello");
    let b: ShortCStr = c"hello".into();
    assert_eq!(s, b);
}

// --- split_once_byte ---

#[test]
fn split_once_byte_mid() {
    let s = ShortCStr::from(c"foo=bar");
    let (l, r) = s.split_once_byte(b'=').unwrap();
    assert_eq!(l.as_bytes().unwrap(), b"foo");
    assert_eq!(r.as_bytes().unwrap(), b"bar");
}

#[test]
fn split_once_byte_start() {
    let s = ShortCStr::from(c"=bar");
    let (l, r) = s.split_once_byte(b'=').unwrap();
    assert_eq!(l.as_bytes().unwrap(), b"");
    assert_eq!(r.as_bytes().unwrap(), b"bar");
}

#[test]
fn split_once_byte_end() {
    let s = ShortCStr::from(c"foo=");
    let (l, r) = s.split_once_byte(b'=').unwrap();
    assert_eq!(l.as_bytes().unwrap(), b"foo");
    assert_eq!(r.as_bytes().unwrap(), b"");
}

#[test]
fn split_once_byte_none() {
    let s = ShortCStr::from(c"foobar");
    assert!(s.split_once_byte(b'=').is_none());
}

#[test]
fn split_once_byte_empty() {
    let s = ShortCStr::from(c"");
    assert!(s.split_once_byte(b'=').is_none());
}

#[test]
fn split_once_byte_long() {
    let s = ShortCStr::from(LONG);
    assert!(s.split_once_byte(b'=').is_none());
}

// --- split_once ---

#[test]
fn split_once_mid() {
    let s = ShortCStr::from(c"foo=bar");
    let (l, r) = s.split_once(b"=").unwrap();
    assert_eq!(l.as_bytes().unwrap(), b"foo");
    assert_eq!(r.as_bytes().unwrap(), b"bar");
}

#[test]
fn split_once_start() {
    let s = ShortCStr::from(c"=bar");
    let (l, r) = s.split_once(b"=").unwrap();
    assert_eq!(l.as_bytes().unwrap(), b"");
    assert_eq!(r.as_bytes().unwrap(), b"bar");
}

#[test]
fn split_once_end() {
    let s = ShortCStr::from(c"foo=");
    let (l, r) = s.split_once(b"=").unwrap();
    assert_eq!(l.as_bytes().unwrap(), b"foo");
    assert_eq!(r.as_bytes().unwrap(), b"");
}

#[test]
fn split_once_none() {
    let s = ShortCStr::from(c"foobar");
    assert!(s.split_once(b"=").is_none());
}

#[test]
fn split_once_empty_sep() {
    let s = ShortCStr::from(c"foo=bar");
    assert!(s.split_once(b"").is_none());
}

#[test]
fn split_once_empty_data() {
    let s = ShortCStr::from(c"");
    assert!(s.split_once(b"=").is_none());
}

#[test]
fn split_once_longer_than_data() {
    let s = ShortCStr::from(c"ab");
    assert!(s.split_once(b"abc").is_none());
}

#[test]
fn split_once_repeated() {
    let s = ShortCStr::from(c"a=b=c");
    let (l, r) = s.split_once(b"=").unwrap();
    assert_eq!(l.as_bytes().unwrap(), b"a");
    assert_eq!(r.as_bytes().unwrap(), b"b=c");
}

#[test]
fn split_once_multibyte_sep() {
    let s = ShortCStr::from(c"Umask:\t0022");
    let (l, r) = s.split_once(b"Umask:\t").unwrap();
    assert_eq!(l.as_bytes().unwrap(), b"");
    assert_eq!(r.as_bytes().unwrap(), b"0022");
}

#[test]
fn split_once_static() {
    let s = ShortCStr::from(LONG);
    let (l, r) = s.split_once(b"lazy dog.").unwrap();
    assert_eq!(
        l.as_bytes().unwrap(),
        b"The quick brown fox jumps over the "
    );
    assert_eq!(
        r.as_bytes().unwrap(),
        b" Pack my box with five dozen liquor jugs. How vexingly quick daft zebras jump!"
    );
}

#[test]
fn split_once_arc() {
    let bytes = b"hello=world this is a longer string that goes to arc";
    let s = ShortCStr::from_vec(bytes.to_vec()).unwrap();
    let (l, r) = s.split_once(b"=").unwrap();
    assert_eq!(l.as_bytes().unwrap(), b"hello");
    assert_eq!(
        r.as_bytes().unwrap(),
        b"world this is a longer string that goes to arc"
    );
}

#[test]
fn split_once_inline() {
    let bytes = b"foo=bar";
    let s = ShortCStr::from_vec(bytes.to_vec()).unwrap();
    let (l, r) = s.split_once(b"=").unwrap();
    assert_eq!(l.as_bytes().unwrap(), b"foo");
    assert_eq!(r.as_bytes().unwrap(), b"bar");
}

#[test]
fn split_once_preserves_static_variant() {
    let s = ShortCStr::from(LONG);
    let (l, r) = s.split_once(b"lazy").unwrap();
    assert_eq!(
        l.as_bytes().unwrap(),
        b"The quick brown fox jumps over the "
    );
    assert_eq!(
        r.as_bytes().unwrap(),
        b" dog. Pack my box with five dozen liquor jugs. How vexingly quick daft zebras jump!"
    );
}

// --- strip_prefix ---

#[test]
fn strip_prefix_match_full() {
    let s = ShortCStr::from(c"hello world");
    let r = s.strip_prefix(b"hello").unwrap();
    assert_eq!(r.as_bytes().unwrap(), b" world");
}

#[test]
fn strip_prefix_partial() {
    let s = ShortCStr::from(c"hello");
    let r = s.strip_prefix(b"he").unwrap();
    assert_eq!(r.as_bytes().unwrap(), b"llo");
}

#[test]
fn strip_prefix_no_match() {
    let s = ShortCStr::from(c"hello");
    assert!(s.strip_prefix(b"x").is_none());
}

#[test]
fn strip_prefix_empty() {
    let s = ShortCStr::from(c"hello");
    let r = s.strip_prefix(b"").unwrap();
    assert_eq!(r.as_bytes().unwrap(), b"hello");
}

#[test]
fn strip_prefix_all() {
    let s = ShortCStr::from(c"hello");
    let r = s.strip_prefix(b"hello").unwrap();
    assert_eq!(r.as_bytes().unwrap(), b"");
}

#[test]
fn strip_prefix_percent() {
    let s = ShortCStr::from(c"%foo");
    let r = s.strip_prefix(b"%").unwrap();
    assert_eq!(r.as_bytes().unwrap(), b"foo");
}

#[test]
fn strip_prefix_long() {
    let s = ShortCStr::from(LONG);
    let prefix = b"The quick ";
    let r = s.strip_prefix(prefix).unwrap();
    assert_eq!(r.as_bytes().unwrap(), &LONG.to_bytes()[prefix.len()..]);
}

// --- new() ---

#[test]
fn new_is_empty() {
    let s = ShortCStr::new();
    assert!(s.is_empty());
    assert_eq!(s.len(), 0);
}

// --- push / extend_from_slice_unchecked ---

#[test]
fn push_up_to_inline_cap() {
    let mut s = ShortCStr::new();
    for (i, &b) in b"abcdefghijklmnopqrstuvwxyzABCD".iter().enumerate() {
        s.push_byte(b).unwrap();
        assert_eq!(s.len(), i + 1);
    }
    assert_eq!(s.as_bytes().unwrap(), b"abcdefghijklmnopqrstuvwxyzABCD");
}

#[test]
fn push_overflows_to_rc() {
    let mut s = ShortCStr::new();
    let payload = b"123456789012345678901234567890!";
    for &b in payload.iter() {
        s.push_byte(b).unwrap();
    }
    assert_eq!(s.as_bytes().unwrap(), payload);
    // should be Arc variant now (31 bytes > INLINE_CAP)
    assert!(s.len() == 31);
}

#[test]
fn push_nul_returns_err() {
    let mut s = ShortCStr::new();
    s.push_byte(b'a').unwrap();
    assert!(s.push_byte(b'\0').is_err());
    // content unchanged
    assert_eq!(s.as_bytes().unwrap(), b"a");
}

#[test]
fn extend_after_rc_mid_subslice() {
    let s: ShortCStr = c"hello world this is more than thirty bytes".into();
    let sub = s.get(6..11).unwrap();
    // sub is an Arc non-tail view → extend_from_slice_unchecked copies
    let mut sub = sub.clone();
    // SAFETY: Inline variant has capacity; Arc variant copies via copy_to_shortcstr.
    unsafe { sub.extend_from_slice_unchecked(b"!") };
    assert_eq!(sub.as_bytes().unwrap(), b"world!");
}

#[test]
fn extend_rc_tail_growth() {
    let raw = b"hello world this is more than thirty bytes";
    let s = ShortCStr::from_vec(raw.to_vec()).unwrap();
    let tail = s.get(6..).unwrap();
    assert_eq!(tail.as_bytes().unwrap(), &raw[6..]);
    let mut tail = tail.clone();
    // SAFETY: Arc tail variant has capacity for one more byte.
    unsafe { tail.extend_from_slice_unchecked(b"!") };
    let mut expected = raw[6..].to_vec();
    expected.push(b'!');
    assert_eq!(tail.as_bytes().unwrap(), &expected);
}

#[test]
fn extend_static_non_tail_rc_copy() {
    // non-tail subslice with n >= INLINE_CAP → case 5 pushes via copy_to_shortcstr
    let s = ShortCStr::from(LONG);
    let sub = s.get(10..50).unwrap(); // 40 bytes > 30 → stays Static
    let mut sub = sub.clone();
    // SAFETY: copies via copy_to_shortcstr into Arc variant.
    unsafe { sub.extend_from_slice_unchecked(b"!") };
    let mut expected = LONG.to_bytes()[10..50].to_vec();
    expected.push(b'!');
    assert_eq!(sub.as_bytes().unwrap(), &expected);
}

#[test]
fn exported_cstr_from_static_non_tail() {
    let s = ShortCStr::from(LONG);
    let sub = s.get(10..50).unwrap();
    assert_eq!(sub.export().as_ref().to_bytes(), &LONG.to_bytes()[10..50]);
}

#[test]
fn exported_cstr_from_static_non_tail_inline() {
    // short non-tail → extend_from_slice_unchecked(&[0]) copies into Inline (case 3)
    let s = ShortCStr::from(c"hello world");
    let sub = s.get(6..).unwrap(); // "world" = 5 bytes ≤ INLINE_CAP
    assert_eq!(sub.export().as_ref().to_bytes(), b"world");
}

#[test]
fn exported_cstr_from_short_non_tail() {
    // short non-tail → ExportedCStr::from appends NUL on Inline (case 1)
    let s = ShortCStr::from(c"hello world");
    let sub = s.get(6..).unwrap();
    assert_eq!(sub.export().as_ref().to_bytes(), b"world");
}

#[test]
fn extend_static_tail_stays_static() {
    // tail subslice > INLINE_CAP → case 2: extend_from_slice_unchecked(&[0]) is no-op
    let s = ShortCStr::from(LONG);
    let tail = s.get(60..).unwrap();
    let len_before = tail.len();
    let mut cloned = tail.clone();
    // SAFETY: Static tail variant with capacity; extend_from_slice_unchecked(&[0]) is no-op here.
    unsafe { cloned.extend_from_slice_unchecked(&[0]) };
    assert_eq!(cloned.len(), len_before);
    assert_eq!(cloned.as_bytes().unwrap(), &LONG.to_bytes()[60..]);
}

// --- push_cstr ---

#[test]
fn push_cstr_inline_empty() {
    let mut s = ShortCStr::new();
    s.push(c"hello");
    assert_eq!(s.as_bytes().unwrap(), b"hello");
}

#[test]
fn push_cstr_inline_existing() {
    let mut s = ShortCStr::from(c"foo");
    s.push(c"bar");
    assert_eq!(s.as_bytes().unwrap(), b"foobar");
}

#[test]
fn push_cstr_empty_cstr() {
    let mut s = ShortCStr::from(c"hello");
    s.push(c"");
    assert_eq!(s.as_bytes().unwrap(), b"hello");
}

#[test]
fn push_cstr_overflows_inline_to_arc() {
    let mut s = ShortCStr::new();
    for _ in 0..30 {
        s.push(c"x");
    }
    assert_eq!(s.len(), 30);
    s.push(c"y");
    assert_eq!(s.len(), 31);
    let expected = vec![b'x'; 30]
        .into_iter()
        .chain(std::iter::once(b'y'))
        .collect::<Vec<u8>>();
    assert_eq!(s.as_bytes().unwrap(), &expected);
}

#[test]
fn push_cstr_static_variant() {
    let s = ShortCStr::from(LONG);
    let tail = s.get(60..).unwrap();
    let mut tail = tail.clone();
    tail.push(c" appended");
    let expected: Vec<u8> = LONG.to_bytes()[60..]
        .iter()
        .copied()
        .chain(b" appended".iter().copied())
        .collect();
    assert_eq!(tail.as_bytes().unwrap(), &expected);
}

#[test]
fn push_cstr_arc_variant() {
    let raw = b"hello world this is more than thirty bytes total";
    let mut s: ShortCStr = ShortCStr::from_vec(raw.to_vec()).unwrap();
    s.push(c" extra");
    assert_eq!(
        s.as_bytes().unwrap(),
        b"hello world this is more than thirty bytes total extra"
    );
}

#[test]
fn push_cstr_arc_non_tail() {
    let raw = b"hello world this is more than thirty bytes total";
    let s: ShortCStr = ShortCStr::from_vec(raw.to_vec()).unwrap();
    let sub = s.get(6..11).unwrap();
    let mut sub = sub.clone();
    sub.push(c" world");
    assert_eq!(sub.as_bytes().unwrap(), b"world world");
}

#[test]
fn push_cstr_special_chars() {
    let mut s = ShortCStr::new();
    s.push(c"tab\there");
    assert_eq!(s.as_bytes().unwrap(), b"tab\there");
}

#[test]
fn push_cstr_multiple() {
    let mut s = ShortCStr::new();
    s.push(c"hello");
    s.push(c" ");
    s.push(c"world");
    assert_eq!(s.as_bytes().unwrap(), b"hello world");
}

// --- ends_with ---

#[test]
fn ends_with_matches() {
    let s = ShortCStr::from(c"hello world");
    assert!(s.ends_with(b"world"));
    assert!(s.ends_with(b""));
    assert!(!s.ends_with(b"hello"));
}

#[test]
fn ends_with_rc() {
    let s: ShortCStr = c"hello world this is long".into();
    assert!(s.ends_with(b"long"));
    assert!(!s.ends_with(b"short"));
}

#[test]
fn contains_found() {
    let s = ShortCStr::from(c"hello world");
    assert!(s.contains(b'o'));
    assert!(s.contains(b'h'));
    assert!(!s.contains(b'z'));
}

// --- contains_bytes ---

#[test]
fn contains_bytes_finds_a_needle() {
    let s = ShortCStr::from(c"sleep 45 &");
    assert!(s.contains_bytes(b"leep"));
    assert!(s.contains_bytes(b"sleep 45"));
    assert!(s.contains_bytes(b"sleep"));
    assert!(s.contains_bytes(b"45"));
}

#[test]
fn contains_bytes_misses() {
    let s = ShortCStr::from(c"sleep 45");
    assert!(!s.contains_bytes(b"leep 46"));
    assert!(!s.contains_bytes(b"z"));
    assert!(!ShortCStr::new().contains_bytes(b"a"));
}

#[test]
fn contains_bytes_empty_needle() {
    assert!(ShortCStr::from(c"anything").contains_bytes(b""));
    assert!(ShortCStr::new().contains_bytes(b""));
}

#[test]
fn contains_bytes_needle_longer_than_the_string() {
    let s = ShortCStr::from(c"sleep");
    assert!(!s.contains_bytes(b"sleepy"));
    assert!(s.contains_bytes(b"sleep"));
}

#[test]
fn find_byte_first_occurrence() {
    let s = ShortCStr::from(c"a[b]c[d]");
    assert_eq!(s.find_byte(b'['), Some(1));
    assert_eq!(s.find_byte(b']'), Some(3));
    assert_eq!(s.find_byte(b'd'), Some(6));
}

#[test]
fn find_byte_absent() {
    let s = ShortCStr::from(c"plain");
    assert_eq!(s.find_byte(b'['), None);
    assert_eq!(ShortCStr::new().find_byte(b'a'), None);
}

#[test]
fn rfind_byte_last_occurrence() {
    let s = ShortCStr::from(c"a/b/c");
    assert_eq!(s.rfind_byte(b'/'), Some(3));
    assert_eq!(s.rfind_byte(b'a'), Some(0));
    assert_eq!(s.rfind_byte(b'c'), Some(4));
}

#[test]
fn rfind_byte_absent_and_empty() {
    let s = ShortCStr::from(c"plain");
    assert_eq!(s.rfind_byte(b'/'), None);
    assert_eq!(ShortCStr::new().rfind_byte(b'a'), None);
}

#[test]
fn strip_suffix_matching() {
    let s = ShortCStr::from(c"arr+");
    assert_eq!(s.strip_suffix(b"+"), Some(ShortCStr::from(c"arr")));
}

#[test]
fn strip_suffix_non_matching() {
    let s = ShortCStr::from(c"plain");
    assert_eq!(s.strip_suffix(b"+"), None);
}

#[test]
fn strip_suffix_longer_than_self() {
    let s = ShortCStr::from(c"a");
    assert_eq!(s.strip_suffix(b"ab"), None);
}

#[test]
fn strip_suffix_equals_self() {
    let s = ShortCStr::from(c"xy");
    assert_eq!(s.strip_suffix(b"xy"), Some(ShortCStr::new()));
}

#[test]
fn strip_suffix_empty_self() {
    assert_eq!(ShortCStr::new().strip_suffix(b"a"), None);
}

#[test]
fn extend_copy_to_inline_via_constructed_arc() {
    // Arc non-tail view < INLINE_CAP → case 3 → copy_to_shortcstr inline path
    let v = Arc::new(b"hello world, this is more than thirty bytes long".to_vec());
    let s = ShortCStr::Arc {
        arc: v,
        offset: 0,
        length: 5,
    };
    let mut s = s;
    // SAFETY: byte is not NUL
    unsafe { s.extend_from_slice_unchecked(b"!") };
    assert_eq!(s.as_bytes().unwrap(), b"hello!");
}

#[test]
fn extend_copy_to_inline_via_constructed_static() {
    // Static non-tail view < INLINE_CAP → case 3 → copy_to_shortcstr inline path
    let s = ShortCStr::Static(c"hello world, this is more than thirty bytes long", 0, 5);
    let mut s = s;
    // SAFETY: byte is not NUL
    unsafe { s.extend_from_slice_unchecked(b"!") };
    assert_eq!(s.as_bytes().unwrap(), b"hello!");
}

#[test]
fn debug_fmt_inline() {
    let s: ShortCStr = c"hello".into();
    assert_eq!(format!("{:?}", s), "\"hello\"");
}

#[test]
fn debug_fmt_static() {
    let s = ShortCStr::from(c"hello");
    assert_eq!(format!("{:?}", s), "\"hello\"");
}

#[test]
fn debug_fmt_arc() {
    let v = Arc::new(b"hello world, this is more than thirty bytes long".to_vec());
    let s = ShortCStr::Arc {
        arc: v,
        offset: 0,
        length: 5,
    };
    assert_eq!(format!("{:?}", s), "\"hello\"");
}

#[test]
fn debug_fmt_invalid() {
    let s = ShortCStr::Arc {
        arc: Arc::new(b"hi".to_vec()),
        offset: 0,
        length: 100,
    };
    assert_eq!(format!("{:?}", s), "\"<BadState>\"");
}

#[test]
fn partial_eq_as_bytes_err() {
    let valid = ShortCStr::from(c"hello");
    let invalid = ShortCStr::Arc {
        arc: Arc::new(b"hi".to_vec()),
        offset: 0,
        length: 100,
    };
    assert_ne!(valid, invalid);
}

// --- fmt::Write ---

#[test]
fn fmt_write_simple() {
    let mut s = ShortCStr::new();
    core::fmt::write(&mut s, format_args!("{}", 42)).unwrap();
    assert!(s.eq_bytes(b"42"));
}

#[test]
fn fmt_write_composite() {
    let mut s = ShortCStr::new();
    core::fmt::write(&mut s, format_args!("{} + {} = {}", 1, 2, 3)).unwrap();
    assert!(s.eq_bytes(b"1 + 2 = 3"));
}

#[test]
fn fmt_write_sequential() {
    let mut s = ShortCStr::new();
    use core::fmt::Write;
    s.write_str("hello").unwrap();
    s.write_str(" ").unwrap();
    s.write_str("world").unwrap();
    assert!(s.eq_bytes(b"hello world"));
}

#[test]
fn fmt_write_overflows_inline() {
    let mut s = ShortCStr::new();
    core::fmt::write(
        &mut s,
        format_args!("{}", "123456789012345678901234567890!"),
    )
    .unwrap();
    assert!(s.eq_bytes(b"123456789012345678901234567890!"));
}

#[test]
fn fmt_write_nul_fails() {
    let mut s = ShortCStr::new();
    use core::fmt::Write;
    assert!(s.write_str("a\0b").is_err());
    assert!(s.eq_bytes(b""));
}

// --- format!() macro ---

#[test]
fn format_simple() {
    let result = sys::format!("hello {}", "world").unwrap();
    assert!(result.eq_bytes(b"hello world"));
}

#[test]
fn format_composite() {
    let result = sys::format!("{} + {} = {}", 1, 2, 3).unwrap();
    assert!(result.eq_bytes(b"1 + 2 = 3"));
}

#[test]
fn format_inline_max() {
    let result = sys::format!("{}", "123456789012345678901234567890").unwrap();
    assert!(result.eq_bytes(b"123456789012345678901234567890"));
}

#[test]
fn format_overflows_to_arc() {
    let result = sys::format!("{}", "123456789012345678901234567890!").unwrap();
    assert!(result.eq_bytes(b"123456789012345678901234567890!"));
}

#[test]
fn format_empty() {
    let result = sys::format!("").unwrap();
    assert!(result.is_empty());
}

#[test]
fn format_nul_err() {
    let result = sys::format!("{}", "a\0b");
    assert!(result.is_err());
}

// --- write!() macro ---

#[test]
fn write_simple() {
    let mut buf = ShortCStr::from(c"hello");
    sys::write!(buf, " {}", "world").unwrap();
    assert!(buf.eq_bytes(b"hello world"));
}

#[test]
fn write_composite() {
    let mut buf = ShortCStr::new();
    sys::write!(buf, "{} + {} = {}", 1, 2, 3).unwrap();
    assert!(buf.eq_bytes(b"1 + 2 = 3"));
}

#[test]
fn write_multiple() {
    let mut buf = ShortCStr::new();
    sys::write!(buf, "hello").unwrap();
    sys::write!(buf, " ").unwrap();
    sys::write!(buf, "world").unwrap();
    assert!(buf.eq_bytes(b"hello world"));
}

#[test]
fn write_overflows_to_arc() {
    let mut buf = ShortCStr::from(c"start");
    sys::write!(buf, " {}", "123456789012345678901234567890!").unwrap();
    assert!(buf.eq_bytes(b"start 123456789012345678901234567890!"));
}

#[test]
fn write_nul_err() {
    let mut buf = ShortCStr::from(c"hello");
    let result = sys::write!(buf, "\0world");
    assert!(result.is_err());
    assert!(buf.eq_bytes(b"hello"));
}

// --- concat ---

#[test]
fn concat_empty() {
    let parts: Vec<ShortCStr> = vec![];
    let result = ShortCStr::concat(&parts.iter().collect::<Vec<_>>());
    assert!(result.is_empty());
}

#[test]
fn concat_single() {
    let s = ShortCStr::from(c"hello");
    let result = ShortCStr::concat(&[&s]);
    assert_eq!(result.as_bytes().unwrap(), b"hello");
}

#[test]
fn concat_two_inline() {
    let a = ShortCStr::from(c"hello");
    let b = ShortCStr::from(c" world");
    let result = ShortCStr::concat(&[&a, &b]);
    assert_eq!(result.as_bytes().unwrap(), b"hello world");
}

#[test]
fn concat_three_inline() {
    let a = ShortCStr::from(c"foo");
    let b = ShortCStr::from(c"=");
    let c = ShortCStr::from(c"bar");
    let result = ShortCStr::concat(&[&a, &b, &c]);
    assert_eq!(result.as_bytes().unwrap(), b"foo=bar");
}

#[test]
fn concat_overflows_to_arc() {
    let a = ShortCStr::from_vec(b"123456789012345678901234567890".to_vec()).unwrap(); // 30 bytes
    let b = ShortCStr::from(c"!");
    let result = ShortCStr::concat(&[&a, &b]);
    assert_eq!(
        result.as_bytes().unwrap(),
        b"123456789012345678901234567890!"
    );
}

#[test]
fn concat_static_and_inline() {
    let static_s = ShortCStr::from(c"static");
    let inline_s: ShortCStr = c"hello".into();
    let result = ShortCStr::concat(&[&static_s, &inline_s]);
    assert_eq!(result.as_bytes().unwrap(), b"statichello");
}

#[test]
fn concat_with_empty() {
    let a = ShortCStr::from(c"hello");
    let empty = ShortCStr::new();
    let result = ShortCStr::concat(&[&a, &empty]);
    assert_eq!(result.as_bytes().unwrap(), b"hello");
}

#[test]
fn concat_empty_parts() {
    let empty1 = ShortCStr::new();
    let empty2 = ShortCStr::new();
    let result = ShortCStr::concat(&[&empty1, &empty2]);
    assert!(result.is_empty());
}

#[test]
fn concat_nul_in_arc_view() {
    // Concat with a ShortCStr that has NUL in its data range — push is infallible
    // because it trusts the ShortCStr invariant; the NUL is already present in the source.
    let nul_s = ShortCStr::Arc {
        arc: Arc::new(b"hi\0there".to_vec()),
        offset: 0,
        length: 3, // includes the NUL at index 2
    };
    let result = ShortCStr::concat(&[&nul_s]);
    assert_eq!(result.as_bytes().unwrap(), b"hi\0");
}

#[test]
fn concat_many_parts_inline() {
    let parts: Vec<ShortCStr> = vec![
        ShortCStr::from(c"a"),
        ShortCStr::from(c"b"),
        ShortCStr::from(c"c"),
        ShortCStr::from(c"d"),
        ShortCStr::from(c"e"),
        ShortCStr::from(c"f"),
    ];
    let result = ShortCStr::concat(&parts.iter().collect::<Vec<_>>());
    assert_eq!(result.as_bytes().unwrap(), b"abcdef");
}

// --- parse ---

#[test]
fn parse_i32_inline() {
    let s: ShortCStr = c"42".into();
    let n: i32 = s.parse().unwrap();
    assert_eq!(n, 42);
}

#[test]
fn parse_i32_negative() {
    let s: ShortCStr = c"-17".into();
    let n: i32 = s.parse().unwrap();
    assert_eq!(n, -17);
}

#[test]
fn parse_i32_zero() {
    let s: ShortCStr = c"0".into();
    let n: i32 = s.parse().unwrap();
    assert_eq!(n, 0);
}

#[test]
fn parse_u32_static() {
    let s = ShortCStr::from(c"999");
    let n: u32 = s.parse().unwrap();
    assert_eq!(n, 999);
}

#[test]
fn parse_i32_max() {
    let s: ShortCStr = c"2147483647".into();
    let n: i32 = s.parse().unwrap();
    assert_eq!(n, i32::MAX);
}

#[test]
fn parse_i32_min() {
    let s: ShortCStr = c"-2147483648".into();
    let n: i32 = s.parse().unwrap();
    assert_eq!(n, i32::MIN);
}

#[test]
fn parse_u32_overflow() {
    let s: ShortCStr = c"4294967296".into(); // u32::MAX + 1
    let result: Result<u32, _> = s.parse();
    assert!(result.is_err());
}

#[test]
fn parse_invalid_digit() {
    let s: ShortCStr = c"abc".into();
    let result: Result<i32, _> = s.parse();
    assert!(result.is_err());
}

#[test]
fn parse_empty_string() {
    let s = ShortCStr::new();
    let result: Result<i32, _> = s.parse();
    assert!(result.is_err());
}

#[test]
fn parse_with_spaces() {
    let s: ShortCStr = c" 42 ".into();
    let result: Result<i32, _> = s.parse();
    assert!(result.is_err());
}

#[test]
fn parse_bool_true() {
    let s: ShortCStr = c"true".into();
    let b: bool = s.parse().unwrap();
    assert!(b);
}

#[test]
fn parse_bool_false() {
    let s: ShortCStr = c"false".into();
    let b: bool = s.parse().unwrap();
    assert!(!b);
}

#[test]
fn parse_bool_invalid() {
    let s: ShortCStr = c"yes".into();
    let result: Result<bool, _> = s.parse();
    assert!(result.is_err());
}

#[test]
fn parse_arc_backed() {
    // Leading zeros produce >30 bytes to force Arc variant; from_str handles them
    let s = ShortCStr::from_vec(b"000000000000000000000000000000123".to_vec()).unwrap();
    let n: i32 = s.parse().unwrap();
    assert_eq!(n, 123);
}

#[test]
fn parse_explicit_type() {
    let s: ShortCStr = c"123".into();
    let n = s.parse::<i64>().unwrap();
    assert_eq!(n, 123_i64);
}

#[test]
fn parse_invalid_utf8() {
    let s = ShortCStr::from_vec(vec![0xFF, 0xFE]).unwrap();
    let result: Result<i32, _> = s.parse();
    assert!(result.is_err());
    assert!(matches!(
        result.unwrap_err().current_context(),
        ShortCStrError::InvalidUtf8
    ));
}

// --- eq_bytes ---

#[test]
fn eq_bytes_matches() {
    let s = ShortCStr::from(c"hello");
    assert!(s.eq_bytes(b"hello"));
}

#[test]
fn eq_bytes_no_match() {
    let s = ShortCStr::from(c"hello");
    assert!(!s.eq_bytes(b"world"));
}

#[test]
fn eq_bytes_empty() {
    let s = ShortCStr::new();
    assert!(s.eq_bytes(b""));
    assert!(!s.eq_bytes(b"a"));
}

#[test]
fn eq_bytes_different_length() {
    let s = ShortCStr::from(c"hi");
    assert!(!s.eq_bytes(b"hello"));
}

#[test]
fn eq_bytes_rc() {
    let s: ShortCStr = c"hello world this is more than thirty bytes total".into();
    assert!(s.eq_bytes(b"hello world this is more than thirty bytes total"));
    assert!(!s.eq_bytes(b"different"));
}

// --- starts_with ---

#[test]
fn starts_with_matches() {
    let s = ShortCStr::from(c"hello world");
    assert!(s.starts_with(b"hello"));
}

#[test]
fn starts_with_full_match() {
    let s = ShortCStr::from(c"hello");
    assert!(s.starts_with(b"hello"));
}

#[test]
fn starts_with_empty_prefix() {
    let s = ShortCStr::from(c"hello");
    assert!(s.starts_with(b""));
}

#[test]
fn starts_with_no_match() {
    let s = ShortCStr::from(c"hello");
    assert!(!s.starts_with(b"world"));
}

#[test]
fn starts_with_longer_prefix() {
    let s = ShortCStr::from(c"hi");
    assert!(!s.starts_with(b"hello"));
}

#[test]
fn starts_with_rc() {
    let s: ShortCStr = c"hello world this is more than thirty bytes total".into();
    assert!(s.starts_with(b"hello"));
    assert!(!s.starts_with(b"world"));
}

// --- split iterator ---

#[test]
fn split_single_no_sep() {
    let s = ShortCStr::from(c"hello");
    let parts: Vec<_> = s.split(b',').collect();
    assert_eq!(parts.len(), 1);
    assert_eq!(parts[0].as_bytes().unwrap(), b"hello");
}

#[test]
fn split_two_parts() {
    let s = ShortCStr::from(c"foo,bar");
    let parts: Vec<_> = s.split(b',').collect();
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0].as_bytes().unwrap(), b"foo");
    assert_eq!(parts[1].as_bytes().unwrap(), b"bar");
}

#[test]
fn split_three_parts() {
    let s = ShortCStr::from(c"a,b,c");
    let parts: Vec<_> = s.split(b',').collect();
    assert_eq!(parts.len(), 3);
    assert_eq!(parts[0].as_bytes().unwrap(), b"a");
    assert_eq!(parts[1].as_bytes().unwrap(), b"b");
    assert_eq!(parts[2].as_bytes().unwrap(), b"c");
}

#[test]
fn split_empty_prefix() {
    let s = ShortCStr::from(c",bar");
    let parts: Vec<_> = s.split(b',').collect();
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0].as_bytes().unwrap(), b"");
    assert_eq!(parts[1].as_bytes().unwrap(), b"bar");
}

#[test]
fn split_empty_suffix() {
    let s = ShortCStr::from(c"foo,");
    let parts: Vec<_> = s.split(b',').collect();
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0].as_bytes().unwrap(), b"foo");
    assert_eq!(parts[1].as_bytes().unwrap(), b"");
}

#[test]
fn split_empty_string() {
    let s = ShortCStr::new();
    let parts: Vec<_> = s.split(b',').collect();
    assert!(parts.is_empty());
}

#[test]
fn split_static() {
    let s = ShortCStr::from(LONG);
    let parts: Vec<_> = s.split(b' ').collect();
    assert!(parts.len() > 1);
    assert_eq!(parts[0].as_bytes().unwrap(), b"The");
}

#[test]
fn split_rc() {
    let raw = b"one,this is more than thirty bytes long in the second part";
    let s: ShortCStr = ShortCStr::from_vec(raw.to_vec()).unwrap();
    assert!(s.len() > 30);
    let parts: Vec<_> = s.split(b',').collect();
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0].as_bytes().unwrap(), b"one");
    assert_eq!(
        parts[1].as_bytes().unwrap(),
        b"this is more than thirty bytes long in the second part"
    );
}

#[test]
fn split_middle_empty() {
    let s = ShortCStr::from(c"a,,b");
    let parts: Vec<_> = s.split(b',').collect();
    assert_eq!(parts.len(), 3);
    assert_eq!(parts[0].as_bytes().unwrap(), b"a");
    assert!(parts[1].is_empty());
    assert_eq!(parts[2].as_bytes().unwrap(), b"b");
}

#[test]
fn split_drain_first() {
    let s = ShortCStr::from(c"foo,bar,baz");
    let mut iter = s.split(b',');
    let a = iter.next().unwrap();
    assert_eq!(a.as_bytes().unwrap(), b"foo");
    let b = iter.next().unwrap();
    assert_eq!(b.as_bytes().unwrap(), b"bar");
    let c = iter.next().unwrap();
    assert_eq!(c.as_bytes().unwrap(), b"baz");
    assert!(iter.next().is_none());
}

#[test]
fn split_drain_all() {
    let s = ShortCStr::from(c"a,b,c");
    let mut iter = s.split(b',');
    let parts: Vec<_> = iter.by_ref().collect();
    assert_eq!(parts.len(), 3);
    assert!(iter.next().is_none());
}

// --- Display (impl fmt::Display) ---

#[test]
fn display_fmt_static() {
    let s = ShortCStr::from(c"hello");
    assert_eq!(format!("{}", s), "hello");
}

#[test]
fn display_fmt_inline() {
    let s: ShortCStr = c"world".into();
    assert_eq!(format!("{}", s), "world");
}

#[test]
fn display_fmt_empty() {
    let s = ShortCStr::new();
    assert_eq!(format!("{}", s), "");
}

#[test]
fn display_fmt_bad_state() {
    let s = ShortCStr::Arc {
        arc: Arc::new(b"hi".to_vec()),
        offset: 0,
        length: 100,
    };
    assert_eq!(format!("{}", s), "<BadState>");
}

// --- ShortCStrError Display ---

#[test]
fn display_error_variants() {
    assert_eq!(
        ShortCStrError::NulByte.to_string(),
        "NUL byte in string data"
    );
    assert_eq!(
        ShortCStrError::BadState.to_string(),
        "internal state is inconsistent"
    );
    assert_eq!(
        ShortCStrError::TooLarge.to_string(),
        "data exceeds inline capacity"
    );
    assert_eq!(
        ShortCStrError::InvalidUtf8.to_string(),
        "invalid UTF-8 in string data"
    );
    assert_eq!(
        ShortCStrError::FromStrFailed.to_string(),
        "string could not be parsed as the requested type"
    );
}

// --- Hash discriminates distinct values ---

#[test]
fn hash_differs_for_different_values() {
    use core::hash::{Hash, Hasher};
    fn h(s: &ShortCStr) -> u64 {
        let mut st = std::collections::hash_map::DefaultHasher::new();
        s.hash(&mut st);
        st.finish()
    }
    assert_ne!(h(&ShortCStr::from(c"hello")), h(&ShortCStr::from(c"world")));
    assert_ne!(
        h(&ShortCStr::from(c"hello")),
        h(&ShortCStr::from(c"hello!"))
    );
}

// --- get at exactly INLINE_MAX bytes stays in-bounds (from_inline boundary) ---

#[test]
fn get_inline_max_length_is_some() {
    let s = ShortCStr::from(LONG);
    let sub = s.get(0..30).unwrap();
    assert_eq!(sub.as_bytes().unwrap(), &LONG.to_bytes()[0..30]);
}

// --- split_once where sep spans the whole string ---

#[test]
fn split_once_sep_equals_data() {
    let s = ShortCStr::from(c"abc");
    let (l, r) = s.split_once(b"abc").unwrap();
    assert_eq!(l.as_bytes().unwrap(), b"");
    assert_eq!(r.as_bytes().unwrap(), b"");
}

// --- parse_base0_int ---

fn ics(b: &[u8]) -> ShortCStr {
    ShortCStr::from_vec(b.to_vec()).unwrap()
}

#[test]
fn base0_int_exact() {
    use sys::IntParse::*;
    assert_eq!(ics(b"42").parse_base0_int(), Exact(42));
    assert_eq!(ics(b"+7").parse_base0_int(), Exact(7));
    assert_eq!(ics(b"-7").parse_base0_int(), Exact(-7));
    assert_eq!(ics(b"  42").parse_base0_int(), Exact(42));
    assert_eq!(ics(b"0x1f").parse_base0_int(), Exact(31));
    assert_eq!(ics(b"0X1F").parse_base0_int(), Exact(31));
    assert_eq!(ics(b"010").parse_base0_int(), Exact(8));
    assert_eq!(ics(b"0b101").parse_base0_int(), Exact(5));
    assert_eq!(ics(b"0B11").parse_base0_int(), Exact(3));
    assert_eq!(ics(b"+0b101").parse_base0_int(), Exact(5));
    assert_eq!(ics(b"0").parse_base0_int(), Exact(0));
    assert_eq!(ics(b"00").parse_base0_int(), Exact(0));
    assert_eq!(ics(b"0x0").parse_base0_int(), Exact(0));
    assert_eq!(ics(b"0b0").parse_base0_int(), Exact(0));
    assert_eq!(
        ics(b"9223372036854775807").parse_base0_int(),
        Exact(i64::MAX)
    );
    assert_eq!(
        ics(b"-9223372036854775808").parse_base0_int(),
        Exact(i64::MIN)
    );
}

#[test]
fn base0_int_trailing() {
    use sys::IntParse::*;
    assert_eq!(ics(b"42x").parse_base0_int(), Trailing(42));
    assert_eq!(ics(b"1.5").parse_base0_int(), Trailing(1));
    assert_eq!(ics(b"5 ").parse_base0_int(), Trailing(5));
    assert_eq!(ics(b"0x1g").parse_base0_int(), Trailing(1));
    assert_eq!(ics(b"08").parse_base0_int(), Trailing(0));
    assert_eq!(ics(b"018").parse_base0_int(), Trailing(1));
    assert_eq!(ics(b"0b101x").parse_base0_int(), Trailing(5));
    assert_eq!(ics(b"-08").parse_base0_int(), Trailing(0));
}

#[test]
fn base0_int_nothing() {
    use sys::IntParse::*;
    assert_eq!(ics(b"").parse_base0_int(), Nothing);
    assert_eq!(ics(b"abc").parse_base0_int(), Nothing);
    assert_eq!(ics(b"+ 5").parse_base0_int(), Nothing);
    assert_eq!(ics(b"--").parse_base0_int(), Nothing);
    assert_eq!(ics(b"0x").parse_base0_int(), Nothing);
    assert_eq!(ics(b"0b").parse_base0_int(), Nothing);
    assert_eq!(ics(b"  ").parse_base0_int(), Nothing);
}

#[test]
fn base0_int_overflow() {
    use sys::IntParse::*;
    assert_eq!(
        ics(b"99999999999999999999").parse_base0_int(),
        Overflow(i64::MAX)
    );
    assert_eq!(
        ics(b"-18446744073709551617").parse_base0_int(),
        Overflow(i64::MIN)
    );
    assert_eq!(
        ics(b"-9223372036854775809").parse_base0_int(),
        Overflow(i64::MIN)
    );
    // A very long input must not panic on `u128` accumulation.
    let long = vec![b'9'; 40];
    assert_eq!(ics(&long).parse_base0_int(), Overflow(i64::MAX));
}

#[test]
fn base0_int_overflow_at_max_prefix() {
    use sys::IntParse::*;
    // `i64::MAX` followed by one more digit overflows (not `Trailing`): the
    // `2^63` accumulation cap is what makes the 19-digit prefix a full
    // overflow rather than a stop at `i64::MAX`.
    assert_eq!(
        ics(b"92233720368547758071").parse_base0_int(),
        Overflow(i64::MAX)
    );
}

#[test]
fn base0_int_overflow_at_min_magnitude_plus_a_digit() {
    use sys::IntParse::*;
    // `i64::MIN`'s magnitude (`2^63`) followed by one more digit is
    // `Overflow`, not `Trailing`: the digit loop stops only once the magnitude
    // is **past** `2^63`. A cap one lower, or a `>=` break, stops on the
    // 19-digit prefix, where `clamp` reads `value == 2^63` as representable
    // and answers `Trailing(i64::MIN)` — a variant the printed number cannot
    // show, so the pin is on the `IntParse` state itself (CATCHING_MUTANTS 2).
    assert_eq!(
        ics(b"-92233720368547758089").parse_base0_int(),
        Overflow(i64::MIN)
    );
}

// --- parse_base0_uint ---

#[test]
fn base0_uint_exact() {
    use sys::UintParse::*;
    assert_eq!(ics(b"42").parse_base0_uint(), Exact(42));
    assert_eq!(ics(b"+7").parse_base0_uint(), Exact(7));
    assert_eq!(ics(b"  42").parse_base0_uint(), Exact(42));
    assert_eq!(ics(b"0x1f").parse_base0_uint(), Exact(31));
    assert_eq!(ics(b"010").parse_base0_uint(), Exact(8));
    assert_eq!(ics(b"0").parse_base0_uint(), Exact(0));
    // The full `u64` range is valid for unsigned conversions.
    assert_eq!(
        ics(b"18446744073709551615").parse_base0_uint(),
        Exact(u64::MAX)
    );
    // A negative input wraps in two's complement (C `strtoull`).
    assert_eq!(ics(b"-1").parse_base0_uint(), Exact(u64::MAX));
    assert_eq!(ics(b"-2").parse_base0_uint(), Exact(u64::MAX - 1));
}

#[test]
fn base0_uint_trailing() {
    use sys::UintParse::*;
    assert_eq!(ics(b"42x").parse_base0_uint(), Trailing(42));
    assert_eq!(ics(b"1.5").parse_base0_uint(), Trailing(1));
    assert_eq!(ics(b"0x1g").parse_base0_uint(), Trailing(1));
    assert_eq!(ics(b"5 ").parse_base0_uint(), Trailing(5));
}

#[test]
fn base0_uint_nothing() {
    use sys::UintParse::*;
    assert_eq!(ics(b"").parse_base0_uint(), Nothing);
    assert_eq!(ics(b"abc").parse_base0_uint(), Nothing);
    assert_eq!(ics(b"+ 5").parse_base0_uint(), Nothing);
    assert_eq!(ics(b"0x").parse_base0_uint(), Nothing);
}

#[test]
fn base0_uint_overflow() {
    use sys::UintParse::*;
    // `u64::MAX + 1` saturates to `u64::MAX`.
    assert_eq!(
        ics(b"18446744073709551616").parse_base0_uint(),
        Overflow(u64::MAX)
    );
    // The plan pin: a negative magnitude past `2^64` wraps to `u64::MAX`.
    assert_eq!(
        ics(b"-18446744073709551617").parse_base0_uint(),
        Overflow(u64::MAX)
    );
    let long = vec![b'9'; 40];
    assert_eq!(ics(&long).parse_base0_uint(), Overflow(u64::MAX));
}

#[test]
fn base0_uint_overflow_at_max_prefix() {
    use sys::UintParse::*;
    // `u64::MAX` followed by one more digit overflows (not `Trailing`): the
    // accumulation cap is the representable bound itself and the loop's break
    // is a strict `>`, so the 20-digit prefix is not a stop.
    assert_eq!(
        ics(b"184467440737095516151").parse_base0_uint(),
        Overflow(u64::MAX)
    );
}

#[test]
fn base0_uint_overflow_at_max_magnitude_plus_a_digit() {
    use sys::UintParse::*;
    // A `>=` break (or a cap one below `u64::MAX`) stops the digit loop **on**
    // the 20-digit `u64::MAX` prefix; `clamp` then sees no overflow and the
    // answer is `Trailing(u64::MAX)`, numerically identical to the clean
    // `Overflow(u64::MAX)`. Only the variant tells them apart.
    assert_eq!(
        ics(b"184467440737095516159").parse_base0_uint(),
        Overflow(u64::MAX)
    );
}

// --- parse_float ---

#[test]
fn float_decimal() {
    let p = ics(b"42").parse_float();
    assert_eq!((p.value, p.consumed, p.range), (42.0, 2, false));
    let p = ics(b"42x").parse_float();
    assert_eq!((p.value, p.consumed, p.range), (42.0, 2, false));
    let p = ics(b".5").parse_float();
    assert_eq!((p.value, p.consumed, p.range), (0.5, 2, false));
    let p = ics(b"5.").parse_float();
    assert_eq!((p.value, p.consumed, p.range), (5.0, 2, false));
    let p = ics(b"1e").parse_float();
    assert_eq!((p.value, p.consumed, p.range), (1.0, 1, false));
    let p = ics(b"1e+5").parse_float();
    assert_eq!((p.value, p.consumed, p.range), (100_000.0, 4, false));
    let p = ics(b".5e-1").parse_float();
    assert_eq!((p.value, p.consumed, p.range), (0.05, 5, false));
    let p = ics(b"5.e1").parse_float();
    assert_eq!((p.value, p.consumed, p.range), (50.0, 4, false));
    let p = ics(b" 3.5").parse_float();
    assert_eq!((p.value, p.consumed, p.range), (3.5, 4, false));
    let p = ics(b"+2.5").parse_float();
    assert_eq!((p.value, p.consumed, p.range), (2.5, 4, false));
    let p = ics(b"08").parse_float();
    assert_eq!((p.value, p.consumed, p.range), (8.0, 2, false));
}

#[test]
fn float_hex() {
    let p = ics(b"0x1.8p1").parse_float();
    assert_eq!((p.value, p.consumed, p.range), (3.0, 7, false));
    let p = ics(b"0x1.8").parse_float();
    assert_eq!((p.value, p.consumed, p.range), (1.5, 5, false));
    let p = ics(b"0x.8p1").parse_float();
    assert_eq!((p.value, p.consumed, p.range), (1.0, 6, false));
    let p = ics(b"0x1p3").parse_float();
    assert_eq!((p.value, p.consumed, p.range), (8.0, 5, false));
    let p = ics(b"0x1p-1").parse_float();
    assert_eq!((p.value, p.consumed, p.range), (0.5, 6, false));
    let p = ics(b"0X.8P1").parse_float();
    assert_eq!((p.value, p.consumed, p.range), (1.0, 6, false));
    // The `a`-`f` and `A`-`F` hex-digit arms (not just `0`-`9`).
    let p = ics(b"0x1.afp2").parse_float();
    assert_eq!((p.value, p.consumed, p.range), (6.734375, 8, false));
    let p = ics(b"0x1.AFP2").parse_float();
    assert_eq!((p.value, p.consumed, p.range), (6.734375, 8, false));
    let p = ics(b"0xabcdefp0").parse_float();
    assert_eq!((p.value, p.consumed, p.range), (11259375.0, 10, false));
    // `p` without digits is not consumed.
    let p = ics(b"0x1p").parse_float();
    assert_eq!((p.value, p.consumed, p.range), (1.0, 3, false));
    let p = ics(b"0x1p-").parse_float();
    assert_eq!((p.value, p.consumed, p.range), (1.0, 3, false));
    let p = ics(b"0x").parse_float();
    assert_eq!((p.value, p.consumed, p.range), (0.0, 2, false));
    let p = ics(b"0x1g").parse_float();
    assert_eq!((p.value, p.consumed, p.range), (1.0, 3, false));
}

#[test]
fn float_hex_sig_16_digit_cap() {
    // Only 16 hex significand digits are accumulated; a 17th digit is ignored
    // (not folded into `sig`), so the value is the 16-digit significand.
    let p = ics(b"0x1234567890abcdef0").parse_float();
    assert_eq!(p.value, 0x1234567890abcdefu64 as f64);
    assert_eq!((p.consumed, p.range), (19, false));
}

#[test]
fn float_inf_nan() {
    let p = ics(b"inf").parse_float();
    assert_eq!((p.value, p.consumed, p.range), (f64::INFINITY, 3, false));
    let p = ics(b"-inf").parse_float();
    assert_eq!(
        (p.value, p.consumed, p.range),
        (f64::NEG_INFINITY, 4, false)
    );
    let p = ics(b"INFINITY").parse_float();
    assert_eq!((p.value, p.consumed, p.range), (f64::INFINITY, 8, false));
    let p = ics(b"infy").parse_float();
    assert_eq!((p.value, p.consumed, p.range), (f64::INFINITY, 3, false));
    let p = ics(b"NaN").parse_float();
    assert!(p.value.is_nan());
    assert_eq!((p.consumed, p.range), (3, false));
    let p = ics(b"-nan").parse_float();
    assert!(p.value.is_nan());
    assert_eq!((p.consumed, p.range), (4, false));
    let p = ics(b"nan(1)").parse_float();
    assert!(p.value.is_nan());
    assert_eq!((p.consumed, p.range), (6, false));
    let p = ics(b"nanny").parse_float();
    assert!(p.value.is_nan());
    assert_eq!((p.consumed, p.range), (3, false));
}

#[test]
fn float_range() {
    let p = ics(b"1e400").parse_float();
    assert_eq!((p.value, p.consumed, p.range), (f64::INFINITY, 5, true));
    let p = ics(b"1e-400").parse_float();
    assert_eq!((p.value, p.consumed, p.range), (0.0, 6, true));
    let p = ics(b"0x1p1024").parse_float();
    assert_eq!((p.value, p.consumed, p.range), (f64::INFINITY, 8, true));
    let p = ics(b"0x1p-1075").parse_float();
    assert_eq!((p.value, p.consumed, p.range), (0.0, 9, true));
}

#[test]
fn float_correctly_rounded() {
    // The parsed value must be the correctly-rounded `f64` (a `sig * 10^exp`
    // multiply double-rounds past 15 digits); these pins kill that mutant.
    assert_eq!(ics(b"0.95").parse_float().value, 0.95f64);
    assert_eq!(ics(b"1.005").parse_float().value, 1.005f64);
    assert_eq!(ics(b"2.675").parse_float().value, 2.675f64);
    // A 20-digit significand round-trips to the same `f64` as core's parser.
    assert_eq!(
        ics(b"0.30000000000000004").parse_float().value,
        0.30000000000000004f64
    );
    assert_eq!(
        ics(b"12345678901234567.0").parse_float().value,
        12345678901234567.0f64
    );
}

#[test]
fn float_nothing() {
    let p = ics(b"").parse_float();
    assert_eq!((p.value, p.consumed, p.range), (0.0, 0, false));
    let p = ics(b"abc").parse_float();
    assert_eq!((p.value, p.consumed, p.range), (0.0, 0, false));
    let p = ics(b"-").parse_float();
    assert_eq!((p.value, p.consumed, p.range), (0.0, 0, false));
    let p = ics(b"e5").parse_float();
    assert_eq!((p.value, p.consumed, p.range), (0.0, 0, false));
    // C `strtod` has no `0b` binary prefix: `0` is parsed, then it stops.
    let p = ics(b"0b101").parse_float();
    assert_eq!((p.value, p.consumed, p.range), (0.0, 1, false));
}

#[test]
fn float_negative_zero() {
    let p = ics(b"-0.0").parse_float();
    assert_eq!(p.value, 0.0);
    assert!(p.value.is_sign_negative());
}

// --- byte accessors (get_byte / first_byte) ---

#[test]
fn get_byte_answers_within_and_past_the_end() {
    let s = ShortCStr::from(c"xy");
    assert_eq!(s.get_byte(1), Some(b'y'));
    assert_eq!(s.get_byte(2), None);
}

#[test]
fn first_byte_answers_non_empty_and_empty() {
    assert_eq!(ShortCStr::from(c"hi").first_byte(), Some(b'h'));
    assert_eq!(ShortCStr::new().first_byte(), None);
}

#[test]
fn byte_accessors_answer_none_on_bad_state() {
    let s = ShortCStr::Arc {
        arc: Arc::new(b"hi".to_vec()),
        offset: 0,
        length: 100,
    };
    assert_eq!(s.get_byte(0), None);
    assert_eq!(s.first_byte(), None);
}

// --- verify / try_as_ref ---

#[test]
fn verify_ok_per_variant() {
    assert!(ShortCStr::new().verify().is_ok());
    assert!(
        ShortCStr::from_slice(b"123456789012345678901234567890")
            .unwrap()
            .verify()
            .is_ok()
    );
    assert!(ShortCStr::from(LONG).verify().is_ok());
    assert!(ShortCStr::from(LONG).get(60..).unwrap().verify().is_ok());
    assert!(ShortCStr::from(LONG).get(10..50).unwrap().verify().is_ok());
    assert!(
        ShortCStr::from_slice(b"1234567890123456789012345678901")
            .unwrap()
            .verify()
            .is_ok()
    );
    let view = ShortCStr::Arc {
        arc: Arc::new(b"hello world".to_vec()),
        offset: 6,
        length: 5,
    };
    assert!(view.verify().is_ok());
}

#[test]
fn verify_bad_state_per_variant() {
    let arc_past_end = ShortCStr::Arc {
        arc: Arc::new(b"hi".to_vec()),
        offset: 0,
        length: 100,
    };
    assert!(matches!(
        arc_past_end.verify(),
        Err(ShortCStrError::BadState)
    ));
    let arc_offset_overflow = ShortCStr::Arc {
        arc: Arc::new(b"hi".to_vec()),
        offset: usize::MAX,
        length: 1,
    };
    assert!(matches!(
        arc_offset_overflow.verify(),
        Err(ShortCStrError::BadState)
    ));
    let arc_interior_nul = ShortCStr::Arc {
        arc: Arc::new(b"a\0b".to_vec()),
        offset: 0,
        length: 3,
    };
    assert!(matches!(
        arc_interior_nul.verify(),
        Err(ShortCStrError::BadState)
    ));
    let static_past_end = ShortCStr::Static(c"hello", 0, 100);
    assert!(matches!(
        static_past_end.verify(),
        Err(ShortCStrError::BadState)
    ));
    let mut buf = [0u8; 30];
    buf[..2].copy_from_slice(b"a\0");
    let inline_interior_nul = ShortCStr::Inline {
        len: InlineSize::_2,
        buf,
    };
    assert!(matches!(
        inline_interior_nul.verify(),
        Err(ShortCStrError::BadState)
    ));
}

#[test]
fn exported_verify_and_try_as_ref_ok_per_variant() {
    for s in [
        ShortCStr::new(),
        ShortCStr::from(c"hello"),
        ShortCStr::from(LONG).get(60..).unwrap(),
        ShortCStr::from(LONG).get(10..50).unwrap(),
        ShortCStr::from_slice(b"1234567890123456789012345678901").unwrap(),
    ] {
        let exported = s.export();
        assert!(exported.verify().is_ok());
        assert_eq!(
            exported.try_as_ref().unwrap().to_bytes(),
            exported.as_ref().to_bytes()
        );
    }
}

#[test]
fn exported_cstr_from_static_non_tail_via_try_as_ref() {
    let s = ShortCStr::from(LONG);
    let sub = s.get(10..50).unwrap();
    assert_eq!(
        sub.export().try_as_ref().unwrap().to_bytes(),
        &LONG.to_bytes()[10..50]
    );
}
