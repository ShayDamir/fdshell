#![allow(clippy::unwrap_used)]

use sys::Pid;

fn self_pid() -> Pid {
    Pid::from_raw(std::process::id() as i32)
}

fn send_tagged(sock: &sys::LocalFd, tag: &core::ffi::CStr, payload: &[u8]) {
    let mem = sys::memfd::memfd_create().unwrap();
    mem.write_all(payload).unwrap();
    sock.send_fd(&mem, tag).unwrap();
}

#[test]
fn the_fatal_tag_reads_as_fatal() {
    let (parent, child) = sys::net::socketpair_with_passcred().unwrap();
    sys::shellfd::set_capture_active(true);
    send_tagged(&child, c"fatal", b"");
    assert!(matches!(
        super::first(&parent, self_pid()).unwrap(),
        Some(super::First::Fatal)
    ));
}

#[test]
fn the_last_arg_tag_reads_as_the_word() {
    let (parent, child) = sys::net::socketpair_with_passcred().unwrap();
    sys::shellfd::set_capture_active(true);
    send_tagged(&child, c"$_", b"last word");
    let word = match super::first(&parent, self_pid()).unwrap() {
        Some(super::First::Word(word)) => word,
        _other => panic!("expected a Word"),
    };
    assert_eq!(word.as_bytes().unwrap(), b"last word");
}

#[test]
fn a_closed_peer_reads_as_none() {
    let (parent, child) = sys::net::socketpair_with_passcred().unwrap();
    drop(child);
    assert!(super::first(&parent, self_pid()).unwrap().is_none());
}

#[test]
fn a_live_peer_with_nothing_sent_reads_as_none() {
    // `WouldBlock`: the peer lives but sent nothing — no message, as with `Closed`.
    let (parent, child) = sys::net::socketpair_with_passcred().unwrap();
    assert!(super::first(&parent, self_pid()).unwrap().is_none());
    drop(child);
}

#[test]
fn a_receive_error_other_than_a_closed_peer_is_reported() {
    let (parent, child) = sys::net::socketpair_with_passcred().unwrap();
    sys::shellfd::set_capture_active(true);
    send_tagged(&child, c"fatal", b"");
    let not_us = Pid::from_raw(self_pid().as_raw() + 1);
    assert!(super::first(&parent, not_us).is_err());
}
