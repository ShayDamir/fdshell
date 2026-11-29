#![allow(deprecated)]

use core::mem::size_of_val;
use sys::siginfo::{SigInfo, WaitStatus};

#[test]
fn siginfo_layout_matches_libc() {
    // SAFETY: zero-initialized SigInfo and siginfo_t are valid for
    // layout comparison (all fields are integers).
    let (ours, theirs) = unsafe {
        (
            core::mem::zeroed::<SigInfo>(),
            core::mem::zeroed::<libc::siginfo_t>(),
        )
    };
    let ob = &raw const ours as usize;
    let tb = &raw const theirs as usize;

    assert_eq!(size_of_val(&ours), size_of_val(&theirs));

    macro_rules! check_field {
        ($field:ident) => {
            assert_eq!(size_of_val(&ours.$field), size_of_val(&theirs.$field));
            assert_eq!(
                (&raw const ours.$field as usize) - ob,
                (&raw const theirs.$field as usize) - tb,
            );
        };
    }
    check_field!(si_signo);
    check_field!(si_errno);
    check_field!(si_code);

    // _pad[0] = padding, _pad[1] = si_pid, _pad[2] = si_uid, _pad[3] = si_status
    macro_rules! check_pad {
        ($field:ident, $pad:literal) => {
            assert_eq!(size_of_val(&ours.$field), size_of_val(&theirs._pad[$pad]));
            assert_eq!(
                (&raw const ours.$field as usize) - ob,
                (&raw const theirs._pad[$pad] as usize) - tb,
            );
        };
    }
    check_pad!(si_pid, 1usize);
    check_pad!(si_uid, 2usize);
    check_pad!(si_status, 3usize);
}

#[test]
fn wait_status_exit_code_returns_correct_values() {
    assert_eq!(WaitStatus::Exited(0).exit_code(), 0);
    assert_eq!(WaitStatus::Exited(42).exit_code(), 42);
    assert_eq!(WaitStatus::Exited(255).exit_code(), 255);

    // Signal exit codes: 128 + signal_number
    assert_eq!(WaitStatus::Signaled(9).exit_code(), 137);
    assert_eq!(WaitStatus::Signaled(11).exit_code(), 139);
    assert_eq!(WaitStatus::Signaled(15).exit_code(), 143);

    // A stop follows the same convention, measured on bash 5.3.9: `^Z` on a
    // foreground job leaves `$?` at 148 = 128 + SIGTSTP, and the shell reports
    // the job as `Stopped` (the `SIGSTOP` row is the same rule at 147).
    assert_eq!(WaitStatus::Stopped(20).exit_code(), 148);
    assert_eq!(WaitStatus::Stopped(19).exit_code(), 147);
}
