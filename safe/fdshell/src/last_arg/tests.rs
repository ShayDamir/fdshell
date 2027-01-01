#![allow(clippy::unwrap_used)]
#![allow(clippy::indexing_slicing)]

use crate::error::launch::LaunchError;
use sys::ShortCStr;

/// Write `count` fill bytes to a memfd in chunks and send it as a `$_`
/// report, so a multi-MiB payload never materialises as one `Vec` (the
/// 128 MB harness cap, and gamma's memory enforcement on top of it).
fn send_chunked(child: &sys::LocalFd, fill: u8, count: usize) {
    let mem = sys::memfd::memfd_create().unwrap();
    let chunk = std::vec![fill; 64 * 1024];
    let mut remaining = count;
    while remaining > 0 {
        let n = remaining.min(chunk.len());
        mem.write_all(chunk.get(..n).unwrap()).unwrap();
        remaining -= n;
    }
    child.send_fd(&mem, c"$_").unwrap();
}

#[test]
fn send_recv_roundtrip() {
    let (parent, child) = sys::net::socketpair_with_passcred().unwrap();
    sys::shellfd::set_capture_active(true);
    let pid = sys::env::getpid();
    let word = ShortCStr::from(c"hello world");
    super::send(&child, &word).unwrap();
    let got = super::recv(&parent, pid).unwrap().unwrap();
    assert!(got.eq_bytes(b"hello world"));
}

#[test]
fn send_recv_empty_word() {
    let (parent, child) = sys::net::socketpair_with_passcred().unwrap();
    sys::shellfd::set_capture_active(true);
    let pid = sys::env::getpid();
    super::send(&child, &ShortCStr::new()).unwrap();
    let got = super::recv(&parent, pid).unwrap().unwrap();
    assert!(got.eq_bytes(b""));
}

/// A receive failure other than a closed peer (here: the credential's pid
/// is this process, not the one asked for) is reported, not mistaken for
/// the child having exited without sending.
#[test]
fn a_receive_error_other_than_a_closed_peer_is_reported() {
    let (parent, child) = sys::net::socketpair_with_passcred().unwrap();
    sys::shellfd::set_capture_active(true);
    super::send(&child, &ShortCStr::from(c"hello")).unwrap();
    let not_us = sys::Pid::from_raw(sys::env::getpid().as_raw() + 1);
    assert!(super::recv(&parent, not_us).is_err());
}

#[test]
fn recv_eof_is_none() {
    let (parent, child) = sys::net::socketpair_with_passcred().unwrap();
    drop(child);
    let pid = sys::env::getpid();
    let got = super::recv(&parent, pid).unwrap();
    assert!(got.is_none());
}

#[test]
fn recv_with_a_live_peer_and_nothing_sent_is_none() {
    // `WouldBlock`: the peer lives but sent nothing — no message, as with EOF.
    let (parent, _child) = sys::net::socketpair_with_passcred().unwrap();
    let pid = sys::env::getpid();
    assert!(super::recv(&parent, pid).unwrap().is_none());
}

#[test]
fn last_word_returns_the_last_field() {
    let fallback = ShortCStr::from(c"cmd");
    let words = [ShortCStr::from(c"one"), ShortCStr::from(c"two")];
    assert!(super::last_word(&words, &fallback).eq_bytes(b"two"));
}

#[test]
fn last_word_falls_back_only_on_an_empty_list() {
    let fallback = ShortCStr::from(c"cmd");
    assert!(super::last_word(&[], &fallback).eq_bytes(b"cmd"));
    // A quoted word that expanded to nothing is an (empty) field: it wins.
    let quoted_empty = [ShortCStr::from(c"one"), ShortCStr::new()];
    assert!(super::last_word(&quoted_empty, &fallback).eq_bytes(b""));
}

#[test]
fn last_word_by_maps_the_last_field() {
    let fallback = ShortCStr::from(c"cmd");
    let map = |w: &ShortCStr| ShortCStr::concat(&[&ShortCStr::from(c"m"), w]);
    let words = [ShortCStr::from(c"one"), ShortCStr::from(c"two")];
    assert!(super::last_word_by(&words, &map, &fallback).eq_bytes(b"mtwo"));
    assert!(super::last_word_by(&[], &map, &fallback).eq_bytes(b"cmd"));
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
    send_chunked(&child, b'a', 8 * 1024 * 1024);
    let err = super::recv(&parent, sys::env::getpid()).unwrap_err();
    assert!(matches!(
        err.current_context(),
        LaunchError::LastArgTooLarge
    ));
}

#[test]
fn a_report_at_the_cap_round_trips_and_one_byte_more_is_refused() {
    let (parent, child) = sys::net::socketpair_with_passcred().unwrap();
    sys::shellfd::set_capture_active(true);
    send_chunked(&child, b'a', super::MAX_REPORT_BYTES);
    let got = super::recv(&parent, sys::env::getpid()).unwrap().unwrap();
    assert_eq!(got.as_bytes().unwrap().len(), super::MAX_REPORT_BYTES);

    let (parent, child) = sys::net::socketpair_with_passcred().unwrap();
    sys::shellfd::set_capture_active(true);
    send_chunked(&child, b'a', super::MAX_REPORT_BYTES + 1);
    let err = super::recv(&parent, sys::env::getpid()).unwrap_err();
    assert!(matches!(
        err.current_context(),
        LaunchError::LastArgTooLarge
    ));
}
