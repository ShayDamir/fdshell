#![allow(clippy::unwrap_used)]

use alloc::vec;

use super::*;

#[test]
fn multi_line_with_trailing_newline() {
    assert_eq!(
        parse(b"alpha\nbeta\n"),
        vec![b"alpha".to_vec(), b"beta".to_vec()]
    );
}

#[test]
fn multi_line_without_trailing_newline() {
    assert_eq!(
        parse(b"alpha\nbeta"),
        vec![b"alpha".to_vec(), b"beta".to_vec()]
    );
}

#[test]
fn single_candidate() {
    assert_eq!(parse(b"alpha"), vec![b"alpha".to_vec()]);
    assert_eq!(parse(b"alpha\n"), vec![b"alpha".to_vec()]);
}

#[test]
fn empty_input_is_empty() {
    assert_eq!(parse(b""), Vec::<Vec<u8>>::new());
}

#[test]
fn empty_lines_skipped_everywhere() {
    assert_eq!(
        parse(b"\nalpha\n\nbeta\n\n"),
        vec![b"alpha".to_vec(), b"beta".to_vec()]
    );
    assert_eq!(parse(b"\n\n"), Vec::<Vec<u8>>::new());
}

#[test]
fn crlf_strips_one_trailing_cr() {
    assert_eq!(
        parse(b"alpha\r\nbeta\r\n"),
        vec![b"alpha".to_vec(), b"beta".to_vec()]
    );
    assert_eq!(parse(b"alpha\r"), vec![b"alpha".to_vec()]);
}

#[test]
fn cr_only_line_becomes_empty_and_is_skipped() {
    assert_eq!(parse(b"\r\n"), Vec::<Vec<u8>>::new());
    assert_eq!(parse(b"\r"), Vec::<Vec<u8>>::new());
}

#[test]
fn interior_bytes_verbatim_no_trimming() {
    assert_eq!(parse(b"a\rb\n"), vec![b"a\rb".to_vec()]);
    assert_eq!(parse(b"  x  \n"), vec![b"  x  ".to_vec()]);
    assert_eq!(parse(b"a\r\r\n"), vec![b"a\r".to_vec()]);
}

#[test]
fn binary_and_non_utf8_bytes_preserved() {
    let input = [b'a', 0, 0xff, b'\n', 0x80, b'b'];
    assert_eq!(
        parse(&input),
        vec![input[..3].to_vec(), input[4..].to_vec()]
    );
}

#[test]
fn exactly_at_cap_is_allowed() {
    let input = vec![b'a'; MAX_ANSWER_BYTES];
    assert_eq!(parse(&input).len(), 1);
    assert_eq!(parse(&input).first().map(Vec::len), Some(MAX_ANSWER_BYTES));
}

#[test]
fn one_byte_over_cap_is_empty() {
    let input = vec![b'a'; MAX_ANSWER_BYTES + 1];
    assert_eq!(parse(&input), Vec::<Vec<u8>>::new());
}

#[test]
fn over_cap_multi_line_is_empty_not_truncated() {
    let mut input = vec![b'a'; MAX_ANSWER_BYTES];
    input.extend_from_slice(b"\nbeta\n");
    assert_eq!(parse(&input), Vec::<Vec<u8>>::new());
}
