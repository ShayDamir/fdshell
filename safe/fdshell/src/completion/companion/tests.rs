#![allow(clippy::unwrap_used)]

use alloc::vec;
use alloc::vec::Vec;

use sys::LocalFd;

use crate::completion::budget::MAX_FRAME_BYTES;
use crate::completion::{Decision, Provider, decide};

use super::{Companion, wire};

fn companion_with(candidates: Vec<Vec<u8>>) -> (Companion, LocalFd) {
    let (shell, peer) = sys::net::socketpair().unwrap();
    let response = wire::response::encode_response(&candidates).unwrap();
    peer.write_all(&response).unwrap();
    (Companion::new(shell).unwrap(), peer)
}

fn ask(provider: &Companion) -> Vec<Vec<u8>> {
    provider.candidates(b"alp", 3, b"alp")
}

#[test]
fn single_candidate() {
    let (provider, _peer) = companion_with(vec![b"alpha".to_vec()]);
    assert_eq!(ask(&provider), vec![b"alpha".to_vec()]);
}

#[test]
fn multiple_candidates_in_order() {
    let (provider, _peer) = companion_with(vec![b"a".to_vec(), b"b".to_vec(), b"c".to_vec()]);
    assert_eq!(
        ask(&provider),
        vec![b"a".to_vec(), b"b".to_vec(), b"c".to_vec()]
    );
}

#[test]
fn empty_response_is_empty_and_decides_nothing() {
    // Two empty frames: `ask` consumes one, `decide` asks again.
    let (shell, peer) = sys::net::socketpair().unwrap();
    let empty = wire::response::encode_response(&Vec::<Vec<u8>>::new()).unwrap();
    peer.write_all(&empty).unwrap();
    peer.write_all(&empty).unwrap();
    let provider = Companion::new(shell).unwrap();
    assert_eq!(ask(&provider), Vec::<Vec<u8>>::new());
    assert!(matches!(
        decide(&provider, b"", 0, b"", None, 80),
        Decision::Nothing
    ));
}

#[test]
fn binary_newline_and_non_utf8_candidates_pass_verbatim() {
    let candidates = vec![vec![0, 0xff, b'\n'], b"x".to_vec()];
    let (provider, _peer) = companion_with(candidates.clone());
    assert_eq!(ask(&provider), candidates);
}

#[test]
fn truncated_frame_from_a_dropped_peer_is_empty() {
    let (shell, peer) = sys::net::socketpair().unwrap();
    // Header declares a 5-byte payload, only 2 bytes arrive.
    peer.write_all(&[0, 0, 0, 5, b'a', b'b']).unwrap();
    drop(peer);
    let provider = Companion::new(shell).unwrap();
    assert_eq!(ask(&provider), Vec::<Vec<u8>>::new());
}

#[test]
fn over_cap_header_is_empty_without_waiting_for_payload() {
    let (shell, peer) = sys::net::socketpair().unwrap();
    let header = (MAX_FRAME_BYTES as u32).to_be_bytes();
    peer.write_all(&header).unwrap();
    let provider = Companion::new(shell).unwrap();
    assert_eq!(ask(&provider), Vec::<Vec<u8>>::new());
}

#[test]
fn malformed_frames_are_empty() {
    let cases: Vec<Vec<u8>> = vec![
        // Bad version.
        vec![0, 0, 0, 5, 2, 0, 0, 0, 0],
        // Candidate length past the end of the payload.
        vec![0, 0, 0, 11, 1, 0, 0, 0, 1, 0, 0, 0, 9, b'a', b'b'],
        // Trailing byte after an empty answer.
        vec![0, 0, 0, 6, 1, 0, 0, 0, 0, 0],
    ];
    for frame in cases {
        let (shell, peer) = sys::net::socketpair().unwrap();
        peer.write_all(&frame).unwrap();
        let provider = Companion::new(shell).unwrap();
        assert_eq!(ask(&provider), Vec::<Vec<u8>>::new());
    }
}

#[test]
fn closed_peer_is_empty() {
    let (shell, peer) = sys::net::socketpair().unwrap();
    drop(peer);
    let provider = Companion::new(shell).unwrap();
    assert_eq!(ask(&provider), Vec::<Vec<u8>>::new());
}

#[test]
fn second_call_reads_the_next_frame() {
    let (shell, peer) = sys::net::socketpair().unwrap();
    let first = wire::response::encode_response(&[b"one".to_vec()]).unwrap();
    let second = wire::response::encode_response(&[b"two".to_vec()]).unwrap();
    peer.write_all(&first).unwrap();
    peer.write_all(&second).unwrap();
    let provider = Companion::new(shell).unwrap();
    assert_eq!(ask(&provider), vec![b"one".to_vec()]);
    assert_eq!(ask(&provider), vec![b"two".to_vec()]);
}

#[test]
fn cursor_over_u32_is_empty_without_a_round_trip() {
    let (provider, _peer) = companion_with(vec![b"alpha".to_vec()]);
    assert_eq!(
        provider.candidates(b"alp", u32::MAX as usize + 1, b"alp"),
        Vec::<Vec<u8>>::new()
    );
}

#[test]
fn request_bytes_match_the_golden_frame() {
    let (provider, peer) = companion_with(vec![b"alpha".to_vec()]);
    assert_eq!(ask(&provider), vec![b"alpha".to_vec()]);
    let mut request = Vec::new();
    while request.len() < 23 {
        let mut chunk = [0u8; 32];
        let n = peer.read(&mut chunk).unwrap();
        assert!(n > 0, "peer saw the request");
        request.extend_from_slice(chunk.get(..n).unwrap());
    }
    let expected: Vec<u8> = vec![
        0, 0, 0, 19, 1, 0, 0, 0, 3, b'a', b'l', b'p', 0, 0, 0, 3, 0, 0, 0, 3, b'a', b'l', b'p',
    ];
    assert_eq!(request, expected);
}
