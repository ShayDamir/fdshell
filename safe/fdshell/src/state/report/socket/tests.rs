#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use std::vec::Vec;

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
