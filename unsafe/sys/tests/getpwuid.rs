#![allow(clippy::unwrap_used)]

//! Pins for the `getpwuid(3)` wrapper (task #614). Only values true in both
//! test environments are pinned (plan §3): the `root` and `nobody` entries
//! every password file has, and a uid no backend answers.

use sys::getpwuid::getpwuid;

fn lookup(uid: u32) -> Option<Vec<u8>> {
    let mut buf = [0u8; 256];
    getpwuid(uid, &mut buf)
        .unwrap()
        .map(|len| buf.get(..len).unwrap().to_vec())
}

#[test]
fn uid_zero_is_root() {
    assert_eq!(lookup(0).as_deref(), Some(&b"root"[..]));
}

#[test]
fn uid_65534_is_nobody() {
    assert_eq!(lookup(65534).as_deref(), Some(&b"nobody"[..]));
}

/// No backend answers this uid on host or in the sandbox (measured: plan §3),
/// so the `None` arm is deterministic in both environments.
#[test]
fn unassigned_uid_is_none() {
    let mut buf = [0u8; 256];
    assert_eq!(getpwuid(2_147_483_647, &mut buf).unwrap(), None);
}

/// A buffer too small for the name is an error, never `Ok(None)`:
/// "no entry" and "no room" are different answers.
#[test]
fn too_small_buffer_is_e2big_not_none() {
    let err = getpwuid(0, &mut [0u8; 1]).unwrap_err();
    assert_eq!(err.errno(), libc::E2BIG);
    assert_eq!(err.syscall(), "getpwuid");
}

/// An exactly-sized buffer holds the name: the guard is `>` (no room
/// is required for a NUL the caller never reads), not `>=`.
#[test]
fn exactly_sized_buffer_holds_root() {
    let mut buf = [0u8; 4];
    assert_eq!(getpwuid(0, &mut buf).unwrap(), Some(4));
    assert_eq!(&buf, b"root");
}
