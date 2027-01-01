#![allow(clippy::unwrap_used)]

use alloc::vec;

use sys::PinnedFd;

use super::*;
use crate::completion::{Decision, decide};

fn captured(raw: i32, bytes: &[u8]) -> Captured {
    Captured::new(PinnedFd::new(raw).unwrap(), bytes)
}

fn ask(provider: &Captured, word: &[u8]) -> Vec<Vec<u8>> {
    provider.candidates(b"", 0, word)
}

#[test]
fn multi_line_capture_returned_as_captured() {
    let provider = captured(3, b"alpha\nbeta\ngamma\n");
    assert_eq!(
        ask(&provider, b""),
        vec![b"alpha".to_vec(), b"beta".to_vec(), b"gamma".to_vec()]
    );
}

#[test]
fn no_filtering_by_word() {
    let provider = captured(3, b"alpha\nbeta\n");
    assert_eq!(
        ask(&provider, b"zzz"),
        vec![b"alpha".to_vec(), b"beta".to_vec()]
    );
    assert_eq!(
        ask(&provider, b"alp"),
        vec![b"alpha".to_vec(), b"beta".to_vec()]
    );
}

#[test]
fn differing_asked_shape_gives_identical_answer() {
    let provider = captured(3, b"alpha\nbeta\n");
    assert_eq!(
        provider.candidates(b"alp", 3, b"alp"),
        provider.candidates(b"", 0, b"")
    );
    assert_eq!(
        provider.candidates(b"other", 99, b"zzz"),
        provider.candidates(b"alp", 3, b"alp")
    );
}

#[test]
fn single_candidate() {
    assert_eq!(ask(&captured(3, b"only"), b""), vec![b"only".to_vec()]);
}

#[test]
fn empty_capture_is_empty_and_decides_nothing() {
    let provider = captured(3, b"");
    assert_eq!(ask(&provider, b""), Vec::<Vec<u8>>::new());
    assert!(matches!(
        decide(&provider, b"", 0, b"", None, 80),
        Decision::Nothing
    ));
}

#[test]
fn over_cap_capture_is_empty() {
    let input = alloc::vec![b'a'; super::external::MAX_ANSWER_BYTES + 1];
    assert_eq!(ask(&captured(3, &input), b""), Vec::<Vec<u8>>::new());
}

#[test]
fn binary_bytes_preserved_verbatim() {
    let input = [b'a', 0, 0xff, b'\n', b'b', b'\r', b'c'];
    let expected = vec![input[..3].to_vec(), input[4..].to_vec()];
    assert_eq!(ask(&captured(3, &input), b""), expected);
}

#[test]
fn trailing_newline_and_crlf_edges() {
    assert_eq!(
        ask(&captured(3, b"alpha\r\nbeta\r\n"), b""),
        vec![b"alpha".to_vec(), b"beta".to_vec()]
    );
    assert_eq!(ask(&captured(3, b"alpha\r"), b""), vec![b"alpha".to_vec()]);
}

#[test]
fn captures_from_different_fds_do_not_bleed() {
    let first = captured(3, b"first\n");
    let second = captured(7, b"second\nthird\n");
    assert_eq!(first.key(), PinnedFd::new(3).unwrap());
    assert_eq!(second.key(), PinnedFd::new(7).unwrap());
    assert_eq!(ask(&first, b""), vec![b"first".to_vec()]);
    assert_eq!(
        ask(&second, b""),
        vec![b"second".to_vec(), b"third".to_vec()]
    );
}
