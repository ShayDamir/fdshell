#![allow(clippy::unwrap_used)]

use crate::completion::budget::MAX_FRAME_BYTES;

use super::{decode_request, encode_request, frame};

fn payload(frame: &[u8]) -> &[u8] {
    frame.get(4..).unwrap()
}

const GOLDEN_REQUEST: [u8; 23] = [
    0, 0, 0, 19, // total payload length
    1,  // VERSION
    0, 0, 0, 3, b'a', b'l', b'p', // buffer
    0, 0, 0, 3, // cursor
    0, 0, 0, 3, b'a', b'l', b'p', // word
];

#[test]
fn encode_request_matches_golden_bytes() {
    assert_eq!(encode_request(b"alp", 3, b"alp").unwrap(), GOLDEN_REQUEST);
}

#[test]
fn decode_request_round_trips_golden_bytes() {
    let (buffer, cursor, word) = decode_request(payload(&GOLDEN_REQUEST)).unwrap();
    assert_eq!(buffer, b"alp");
    assert_eq!(cursor, 3);
    assert_eq!(word, b"alp");
}

#[test]
fn decode_request_round_trips_empty_and_binary_fields() {
    let encoded = encode_request(&[0, 0xff, b'\n'], 0, b"").unwrap();
    let (buffer, cursor, word) = decode_request(payload(&encoded)).unwrap();
    assert_eq!(buffer, &[0, 0xff, b'\n']);
    assert_eq!(cursor, 0);
    assert_eq!(word, b"");
}

#[test]
fn decode_request_rejects_bad_version() {
    let mut payload = payload(&GOLDEN_REQUEST).to_vec();
    *payload.get_mut(0).unwrap() = 2;
    assert!(decode_request(&payload).is_none());
}

#[test]
fn decode_request_rejects_truncated_payload() {
    assert!(decode_request(GOLDEN_REQUEST.get(4..12).unwrap()).is_none());
    assert!(decode_request(&[]).is_none());
}

#[test]
fn decode_request_rejects_trailing_bytes() {
    let mut payload = payload(&GOLDEN_REQUEST).to_vec();
    payload.push(0);
    assert!(decode_request(&payload).is_none());
}

#[test]
fn decode_request_rejects_length_past_end() {
    // buffer_len says 9, only 3 bytes follow before the cursor field.
    let payload = [1u8, 0, 0, 0, 9, b'a', b'l', b'p', 0, 0, 0, 0, 0, 0, 0, 0];
    assert!(decode_request(&payload).is_none());
}

#[test]
fn encode_request_rejects_cursor_over_u32() {
    assert!(encode_request(b"", u32::MAX as usize + 1, b"").is_none());
}

#[test]
fn encode_request_rejects_over_cap_buffer() {
    let buffer = alloc::vec![b'a'; MAX_FRAME_BYTES];
    assert!(encode_request(&buffer, 0, b"").is_none());
}

#[test]
fn frame_rejects_over_cap_payload() {
    let payload = alloc::vec![0u8; MAX_FRAME_BYTES - 3];
    assert!(frame(&payload).is_none());
    assert!(frame(&alloc::vec![0u8; MAX_FRAME_BYTES - 4]).is_some());
}
