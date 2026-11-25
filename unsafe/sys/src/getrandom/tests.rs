#![allow(clippy::unwrap_used)]

use super::*;
use crate::syscall_error_from::UNKNOWN;

/// A flag bit the kernel has never defined, so the answer is its own flag
/// validation rather than a source the wrapper chose.
const UNDEFINED_FLAG: u32 = 1 << 20;

/// The kill-pin for whole-function mutants of [`fill`]: a body replaced by
/// `Ok(0)`/`Ok(1)` gets the count wrong, and a successful no-write leaves the
/// seed intact everywhere. Asserting that *no* seed byte survived would be
/// flaky (a random byte hits the seed once per 256), so the pin is the one that
/// fails exactly under a mutation.
#[test]
fn seeded_fill_is_replaced_whole() {
    const SEED: u8 = 0x5a;
    let mut buf = [SEED; 16];
    assert_eq!(fill(&mut buf, 0).unwrap(), 16);
    assert!(buf.iter().any(|&byte| byte != SEED));
}

/// The exact variant is a pin only an in-crate test can make (outside the crate
/// the `unknown` syscall name is not assertable, only `errno()`).
#[test]
fn invalid_flag_answers_einval_variant() {
    let mut buf = [0u8; 16];
    let err = fill(&mut buf, UNDEFINED_FLAG).unwrap_err();
    assert_eq!(err, SyscallError::EINVAL(UNKNOWN));
}

/// Measured on the current kernel: a zero-length request answers `Ok(0)` — the
/// flag check runs first (the row above proves it), and at length 0 the kernel
/// never dereferences the pointer an empty slice hands it. The documented usage
/// stays a non-empty buffer; this row pins the observed answer.
#[test]
fn empty_buffer_answers_zero_measured() {
    assert_eq!(fill(&mut [], 0).unwrap(), 0);
}
