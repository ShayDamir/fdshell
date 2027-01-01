//! The response half of the wire protocol: `[VERSION][count]` then a
//! `[len][bytes]` entry per candidate, framed like a request.

use alloc::vec::Vec;

use super::{VERSION, frame, push_len, take_bytes, take_u32};
use crate::completion::budget::{MAX_CANDIDATES, MAX_FRAME_BYTES};

pub(crate) fn encode_response(candidates: &[Vec<u8>]) -> Option<Vec<u8>> {
    if candidates.len() > MAX_CANDIDATES {
        return None;
    }
    let mut payload_len = 5usize.saturating_add(4 * candidates.len());
    for candidate in candidates {
        payload_len = payload_len.saturating_add(candidate.len());
    }
    if payload_len > MAX_FRAME_BYTES - 4 {
        return None;
    }
    let mut payload = Vec::new();
    payload.push(VERSION);
    push_len(&mut payload, candidates.len());
    for candidate in candidates {
        push_len(&mut payload, candidate.len());
        payload.extend_from_slice(candidate);
    }
    frame(&payload)
}

pub(crate) fn decode_response(payload: &[u8]) -> Option<Vec<Vec<u8>>> {
    let version = payload.first().copied()?;
    let mut rest = payload.get(1..)?;
    if version != VERSION {
        return None;
    }
    let (count, next) = take_u32(rest)?;
    rest = next;
    if count as usize > MAX_CANDIDATES {
        return None;
    }
    let mut out = Vec::new();
    for _ in 0..count {
        let (len, next) = take_u32(rest)?;
        rest = next;
        let (bytes, next) = take_bytes(rest, len as usize)?;
        rest = next;
        out.push(bytes.to_vec());
    }
    if !rest.is_empty() {
        return None;
    }
    Some(out)
}

#[cfg(test)]
mod tests;
