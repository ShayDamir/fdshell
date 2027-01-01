//! The companion wire protocol: length-prefixed binary frames, big-endian
//! `u32` integers. A frame is `[payload_len: u32][payload]`; the request
//! payload is `[VERSION][buffer_len][buffer][cursor][word_len][word]` and
//! the response payload is `[VERSION][count]` plus `[len][bytes]` per
//! candidate. No path string, fd number, or `/proc/self/fd/N` appears in
//! either direction: directory identity is omitted, the companion
//! resolving relative to the pinned dirfd handed to it at launch.
//!
//! Decoding is strict and infallible-shaped: every malformed, truncated,
//! over-cap, or wrong-version payload is `None`, never a panic.

pub(crate) mod response;

pub(crate) use response::decode_response;

use alloc::vec::Vec;

use crate::completion::budget::MAX_FRAME_BYTES;

/// Protocol version carried as the first byte of every payload.
pub(crate) const VERSION: u8 = 1;

pub(crate) fn encode_request(buffer: &[u8], cursor: usize, word: &[u8]) -> Option<Vec<u8>> {
    let cursor = u32::try_from(cursor).ok()?;
    let payload_len = 13usize
        .saturating_add(buffer.len())
        .saturating_add(word.len());
    if payload_len > MAX_FRAME_BYTES - 4 {
        return None;
    }
    let mut payload = Vec::new();
    payload.push(VERSION);
    push_len(&mut payload, buffer.len());
    payload.extend_from_slice(buffer);
    payload.extend_from_slice(&cursor.to_be_bytes());
    push_len(&mut payload, word.len());
    payload.extend_from_slice(word);
    frame(&payload)
}

pub(crate) fn decode_request(payload: &[u8]) -> Option<(&[u8], usize, &[u8])> {
    let version = payload.first().copied()?;
    let mut rest = payload.get(1..)?;
    if version != VERSION {
        return None;
    }
    let (buffer_len, next) = take_u32(rest)?;
    rest = next;
    let (buffer, next) = take_bytes(rest, buffer_len as usize)?;
    rest = next;
    let (cursor, next) = take_u32(rest)?;
    rest = next;
    let (word_len, next) = take_u32(rest)?;
    rest = next;
    let (word, next) = take_bytes(rest, word_len as usize)?;
    if !next.is_empty() {
        return None;
    }
    Some((buffer, cursor as usize, word))
}

/// Prefix `payload` with its length, rejecting a total over the cap.
/// Callers cap the payload first, so `len` always fits in a `u32`.
pub(crate) fn frame(payload: &[u8]) -> Option<Vec<u8>> {
    if payload.len() > MAX_FRAME_BYTES - 4 {
        return None;
    }
    let mut out = Vec::with_capacity(payload.len() + 4);
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(payload);
    Some(out)
}

fn push_len(out: &mut Vec<u8>, len: usize) {
    out.extend_from_slice(&(len as u32).to_be_bytes());
}

fn take_u32(bytes: &[u8]) -> Option<(u32, &[u8])> {
    let (head, rest) = bytes.split_at_checked(4)?;
    let mut array = [0u8; 4];
    array.copy_from_slice(head);
    Some((u32::from_be_bytes(array), rest))
}

fn take_bytes(bytes: &[u8], len: usize) -> Option<(&[u8], &[u8])> {
    bytes.split_at_checked(len)
}

#[cfg(test)]
mod tests;
