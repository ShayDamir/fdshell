#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use std::vec;
use std::vec::Vec;

use crate::error::launch::LaunchError;
use sys::ShortCStr;

fn wire(bytes: &[u8]) -> Arc<Vec<u8>> {
    Arc::new(bytes.to_vec())
}

fn word(bytes: &[u8]) -> ShortCStr {
    ShortCStr::from_vec(bytes.to_vec()).unwrap()
}

fn self_pid() -> sys::Pid {
    sys::Pid::from_raw(std::process::id() as i32)
}

fn pair(name: &[u8], value: &[u8]) -> (ShortCStr, ShortCStr) {
    (word(name), word(value))
}

/// Like [`send_tagged`], but writes `count` fill bytes in chunks so a 64 MiB
/// payload never materialises as one `Vec` (the 128 MB harness cap).
fn send_chunked(sock: &sys::LocalFd, tag: &core::ffi::CStr, prefix: &[u8], fill: u8, count: usize) {
    let mem = sys::memfd::memfd_create().unwrap();
    mem.write_all(prefix).unwrap();
    let chunk = vec![fill; 64 * 1024];
    let mut remaining = count;
    while remaining > 0 {
        let n = remaining.min(chunk.len());
        mem.write_all(chunk.get(..n).unwrap()).unwrap();
        remaining -= n;
    }
    sock.send_fd(&mem, tag).unwrap();
}

/// Send a payload the channel's own tag, from `sock`, so `recv` on the peer end
/// reads a foreign-tagged message back as `None`.
fn send_tagged(sock: &sys::LocalFd, tag: &core::ffi::CStr, payload: &[u8]) {
    let mem = sys::memfd::memfd_create().unwrap();
    mem.write_all(payload).unwrap();
    sock.send_fd(&mem, tag).unwrap();
}

#[test]
fn a_sent_pair_comes_back_unchanged() {
    let (parent, child) = sys::net::socketpair_with_passcred().unwrap();
    sys::shellfd::set_capture_active(true);
    super::send(&child, &pair(b"name", b"value")).unwrap();
    let (name, value) = super::recv(&parent, self_pid()).unwrap().unwrap();
    assert_eq!(name.as_bytes().unwrap(), b"name");
    assert_eq!(value.as_bytes().unwrap(), b"value");
}

#[test]
fn an_empty_half_survives_the_wire() {
    for (name, value) in [
        (b"x".as_slice(), b"".as_slice()),
        (b"".as_slice(), b"d".as_slice()),
    ] {
        let (parent, child) = sys::net::socketpair_with_passcred().unwrap();
        sys::shellfd::set_capture_active(true);
        super::send(&child, &pair(name, value)).unwrap();
        let (got_name, got_value) = super::recv(&parent, self_pid()).unwrap().unwrap();
        assert_eq!(got_name.as_bytes().unwrap(), name);
        assert_eq!(got_value.as_bytes().unwrap(), value);
    }
}

/// The drain stops at a tag that is not the channel's — the message belongs to a
/// capture slot, and only the capture loop may read it.
#[test]
fn a_foreign_tag_ends_the_drain() {
    let (parent, child) = sys::net::socketpair_with_passcred().unwrap();
    sys::shellfd::set_capture_active(true);
    send_tagged(&child, c"openat2", b"x\0d");
    assert!(super::recv(&parent, self_pid()).unwrap().is_none());
}

#[test]
fn a_closed_peer_ends_the_drain() {
    let (parent, child) = sys::net::socketpair_with_passcred().unwrap();
    drop(child);
    assert!(super::recv(&parent, self_pid()).unwrap().is_none());
}

#[test]
fn a_live_peer_with_nothing_sent_ends_the_drain() {
    // `WouldBlock`: the peer lives but sent nothing — no message, as with `Closed`.
    let (parent, _child) = sys::net::socketpair_with_passcred().unwrap();
    assert!(super::recv(&parent, self_pid()).unwrap().is_none());
}

#[test]
fn decode_splits_at_the_separator() {
    let (name, value) = super::decode(&wire(b"x\0d")).unwrap();
    assert_eq!(name.as_bytes().unwrap(), b"x");
    assert_eq!(value.as_bytes().unwrap(), b"d");
    let (name, value) = super::decode(&wire(b"\0d")).unwrap();
    assert_eq!(name.as_bytes().unwrap(), b"");
    assert_eq!(value.as_bytes().unwrap(), b"d");
    // No separator, no pair: the drain's reader has nothing to commit.
    assert!(super::decode(&wire(b"no separator here")).is_none());
}

#[test]
fn decode_round_trips_long_halves() {
    let name = b"1234567890123456789012345678901"; // 31 bytes
    let value = b"abcdefghijklmnopqrstuvwxyz0123456789"; // 36 bytes
    let mut wire_bytes = name.to_vec();
    wire_bytes.push(0);
    wire_bytes.extend_from_slice(value);
    let (got_name, got_value) = super::decode(&Arc::new(wire_bytes)).unwrap();
    assert_eq!(got_name.as_bytes().unwrap(), name);
    assert_eq!(got_value.as_bytes().unwrap(), value);
}

#[test]
fn decode_rejects_a_nul_inside_the_value_half() {
    assert!(super::decode(&wire(b"x\0a\0b")).is_none());
}

/// The guard reads only a closed peer; any other receive failure is the caller's
/// and must cross as an `Err`. The message is the channel's own, on a socket that
/// carries credentials, but the peer's pid is this process and not the one asked
/// for — the credential check fails, and the drain's reader reports it instead of
/// ending quietly.
#[test]
fn a_receive_error_other_than_a_closed_peer_is_reported() {
    let (parent, child) = sys::net::socketpair_with_passcred().unwrap();
    sys::shellfd::set_capture_active(true);
    send_tagged(&child, c":=", b"x\0d");
    let not_us = sys::Pid::from_raw(std::process::id() as i32 + 1);
    assert!(super::recv(&parent, not_us).is_err());
}

/// 8 MiB: well over the 1 MiB cap, but small enough that a cap-disabled
/// mutant reads it whole (memfd + receiver `Vec`) without tripping
/// gamma's 128 MiB cgroup enforcement, so the mutant dies by assertion
/// instead of OOM-killing nextest. The cap check itself is size-blind:
/// the same first-chunk crossing refuses the measured 64 MiB payload.
#[test]
fn a_report_well_over_the_cap_is_refused_not_stored() {
    let (parent, child) = sys::net::socketpair_with_passcred().unwrap();
    sys::shellfd::set_capture_active(true);
    send_chunked(&child, c":=", b"BIG\0", b'a', 8 * 1024 * 1024);
    let err = super::recv(&parent, self_pid()).unwrap_err();
    assert!(matches!(err.current_context(), LaunchError::ReportTooLarge));
}

#[test]
fn a_wire_at_the_cap_round_trips_and_one_byte_more_is_refused() {
    // Name (1) + separator (1) + value, so the wire length is the cap.
    let (parent, child) = sys::net::socketpair_with_passcred().unwrap();
    sys::shellfd::set_capture_active(true);
    let mut wire_bytes = Vec::from(b"n\0".as_slice());
    wire_bytes.extend_from_slice(&vec![b'v'; super::MAX_REPORT_BYTES - 2]);
    send_tagged(&child, c":=", &wire_bytes);
    let (name, value) = super::recv(&parent, self_pid()).unwrap().unwrap();
    assert_eq!(name.as_bytes().unwrap(), b"n");
    assert_eq!(value.as_bytes().unwrap().len(), super::MAX_REPORT_BYTES - 2);

    let (parent, child) = sys::net::socketpair_with_passcred().unwrap();
    sys::shellfd::set_capture_active(true);
    let mut wire_bytes = Vec::from(b"n\0".as_slice());
    wire_bytes.extend_from_slice(&vec![b'v'; super::MAX_REPORT_BYTES - 1]);
    send_tagged(&child, c":=", &wire_bytes);
    let err = super::recv(&parent, self_pid()).unwrap_err();
    assert!(matches!(err.current_context(), LaunchError::ReportTooLarge));
}
