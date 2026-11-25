#![allow(clippy::unwrap_used)]

//! Pins for the `getrandom(2)` wrapper (task #650), public surface only: the
//! length of the fill, two calls differing, the non-blocking flag's answer on a
//! ready entropy source, and one error path.
//!
//! A row that starts from a seed byte asserts the seed is not intact rather
//! than that every byte moved: a random byte hits the seed once per 256, so the
//! stronger assertion is flaky while the weaker one fails on any mutant that
//! stops writing.

use sys::SyscallError;
use sys::getrandom::{GRND_NONBLOCK, fill};

/// The seed every row starts from (see the module docs).
const SEED: u8 = 0x5a;

/// A flag bit the kernel has never defined, so the answer is its own flag
/// validation rather than a source the wrapper chose.
const UNDEFINED_FLAG: u32 = 1 << 20;

#[test]
fn fill_returns_the_requested_length() {
    // 256 is the boundary up to which a read from an initialised source is
    // guaranteed complete, so both sides of it are pinned.
    for len in [16, 256] {
        let mut whole = [SEED; 256];
        let buf = whole.get_mut(..len).unwrap();
        assert_eq!(fill(buf, 0).unwrap(), len);
        assert!(buf.iter().any(|&byte| byte != SEED));
    }
}

#[test]
fn two_calls_differ() {
    let mut first = [0u8; 16];
    let mut second = [0u8; 16];
    assert_eq!(fill(&mut first, 0).unwrap(), 16);
    assert_eq!(fill(&mut second, 0).unwrap(), 16);
    // The chance two 16-byte reads collide is 2^-128: deterministic in practice.
    assert_ne!(first, second);
}

/// The pool is initialised in both test environments (both run on a booted
/// kernel), so `GRND_NONBLOCK` answers the full fill and never `EAGAIN`. The
/// row states the assumption it rests on.
#[test]
fn nonblock_answers_full_fill_on_ready_source() {
    let mut buf = [SEED; 16];
    assert_eq!(fill(&mut buf, GRND_NONBLOCK).unwrap(), 16);
    assert!(buf.iter().any(|&byte| byte != SEED));
}

#[test]
fn invalid_flag_reports_einval() {
    let mut buf = [SEED; 16];
    let err: SyscallError = fill(&mut buf, UNDEFINED_FLAG).unwrap_err();
    assert_eq!(err.errno(), libc::EINVAL);
}
