#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
//! Pins of the `select` choice interpretation (task #870): bash's
//! `valid_number` (`strtoimax` semantics) and the selection it drives.

use super::*;
use alloc::vec;
use sys::{ImportedStr, ShortCStr};

fn word(bytes: &[u8]) -> ImportedStr {
    let value = ShortCStr::from_vec(bytes.to_vec()).unwrap();
    ImportedStr::shell(value)
}

#[test]
fn valid_numbers_are_strtoimax_shaped() {
    assert_eq!(parse_number(b"1"), Some(1));
    assert_eq!(parse_number(b"01"), Some(1));
    assert_eq!(parse_number(b"+1"), Some(1));
    assert_eq!(parse_number(b"  2  "), Some(2));
    assert_eq!(parse_number(b"\t3\r"), Some(3));
    assert_eq!(parse_number(b"10"), Some(10));
    assert_eq!(parse_number(b"-0"), Some(0));
}

#[test]
fn invalid_numbers_are_empty() {
    for line in [
        b"".as_slice(),
        b" ".as_slice(),
        b"-1".as_slice(),
        b"1.0".as_slice(),
        b"1 2".as_slice(),
        b"a".as_slice(),
        b"+".as_slice(),
        b"-".as_slice(),
        b"99999999999999999999999".as_slice(),
        // `checked_add` overflow (the `checked_mul` arm is the longer one).
        b"9223372036854775808".as_slice(),
    ] {
        assert_eq!(parse_number(line), None, "{line:?}");
    }
    // `0` parses but selects nothing: the range check in `selection` owns it.
    assert_eq!(parse_number(b"0"), Some(0));
}

#[test]
fn selection_picks_the_word_in_range() {
    let words = vec![word(b"a"), word(b"b"), word(b"c")];
    assert_eq!(selection(b"1", &words), b"a".to_vec());
    assert_eq!(selection(b"3", &words), b"c".to_vec());
    assert_eq!(selection(b" 2 ", &words), b"b".to_vec());
}

#[test]
fn selection_is_empty_out_of_range_and_invalid() {
    let words = vec![word(b"a"), word(b"b")];
    assert_eq!(selection(b"0", &words), Vec::new());
    assert_eq!(selection(b"3", &words), Vec::new());
    assert_eq!(selection(b"x", &words), Vec::new());
    assert_eq!(selection(b"  ", &words), Vec::new());
}
