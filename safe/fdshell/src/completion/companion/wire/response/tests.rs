#![allow(clippy::unwrap_used)]

use alloc::vec;
use alloc::vec::Vec;

use crate::completion::budget::{MAX_CANDIDATES, MAX_FRAME_BYTES};

use super::{decode_response, encode_response};

fn payload(frame: &[u8]) -> &[u8] {
    frame.get(4..).unwrap()
}

// payload: VERSION, count 2, len 5 "alpha", len 4 "beta" (22 bytes)
const GOLDEN_RESPONSE: [u8; 26] = [
    0, 0, 0, 22, 1, 0, 0, 0, 2, 0, 0, 0, 5, b'a', b'l', b'p', b'h', b'a', 0, 0, 0, 4, b'b', b'e',
    b't', b'a',
];

#[test]
fn encode_response_matches_golden_bytes() {
    let candidates = vec![b"alpha".to_vec(), b"beta".to_vec()];
    assert_eq!(encode_response(&candidates).unwrap(), GOLDEN_RESPONSE);
}

#[test]
fn decode_response_round_trips_golden_bytes() {
    let decoded = decode_response(payload(&GOLDEN_RESPONSE)).unwrap();
    assert_eq!(decoded, vec![b"alpha".to_vec(), b"beta".to_vec()]);
}

#[test]
fn decode_response_round_trips_empty_single_and_binary() {
    assert_eq!(
        decode_response(payload(&encode_response(&[]).unwrap())).unwrap(),
        Vec::<Vec<u8>>::new()
    );
    let single = vec![b"only".to_vec()];
    assert_eq!(
        decode_response(payload(&encode_response(&single).unwrap())).unwrap(),
        single
    );
    let binary = vec![vec![0, 0xff, b'\n'], b"x".to_vec()];
    assert_eq!(
        decode_response(payload(&encode_response(&binary).unwrap())).unwrap(),
        binary
    );
}

#[test]
fn decode_response_rejects_bad_version() {
    let mut payload = payload(&GOLDEN_RESPONSE).to_vec();
    *payload.get_mut(0).unwrap() = 99;
    assert!(decode_response(&payload).is_none());
}

#[test]
fn decode_response_rejects_truncated_entry() {
    assert!(decode_response(GOLDEN_RESPONSE.get(4..12).unwrap()).is_none());
    assert!(decode_response(&[]).is_none());
}

#[test]
fn decode_response_rejects_length_past_end() {
    // count 1, len 9, only 2 bytes follow.
    let payload = [1u8, 0, 0, 0, 1, 0, 0, 0, 9, b'a', b'b'];
    assert!(decode_response(&payload).is_none());
}

#[test]
fn decode_response_rejects_trailing_bytes() {
    let mut payload = payload(&GOLDEN_RESPONSE).to_vec();
    payload.push(0);
    assert!(decode_response(&payload).is_none());
}

#[test]
fn decode_response_rejects_count_over_cap() {
    let payload = [1u8, 0, 0, 0, 101]; // count = MAX_CANDIDATES + 1
    assert_eq!(decode_response(&payload), None);
}

#[test]
fn encode_response_rejects_count_over_cap() {
    let candidates = vec![b"x".to_vec(); MAX_CANDIDATES + 1];
    assert!(encode_response(&candidates).is_none());
}

#[test]
fn encode_response_rejects_over_cap_candidate() {
    let candidates = vec![alloc::vec![b'a'; MAX_FRAME_BYTES]];
    assert!(encode_response(&candidates).is_none());
}
