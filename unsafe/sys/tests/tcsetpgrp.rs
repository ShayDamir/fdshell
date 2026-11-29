#![allow(clippy::unwrap_used)]

use sys::env::getpid;
use sys::errno::ENOTTY;
use sys::pty::openpty;
use sys::setpgid::ProcessGroup;
use sys::tcsetpgrp::{tcgetpgrp, tcsetpgrp};
use sys::{ImportedFd, LocalFd};

/// A fresh `openpty()` pair has no foreground process group, and every measured
/// answer says so (this host, pinned from the harness): the **slave** — the terminal
/// itself — answers `ENOTTY` in both directions, because no session has taken control
/// of it; the **master** answers the empty group `0` for a read and `ENOTTY` for a
/// hand-over. A shell that owns its terminal is the caller these calls are built for;
/// this row pins the answers of a terminal that nobody owns.
#[test]
fn a_fresh_pty_has_no_foreground_group() {
    let (master, slave) = openpty().unwrap();
    let own = ProcessGroup::from_leader(&getpid());

    assert_eq!(tcgetpgrp(&imported(&slave)).err().unwrap().errno(), ENOTTY);
    assert_eq!(
        tcsetpgrp(&imported(&slave), &own).err().unwrap().errno(),
        ENOTTY
    );

    assert_eq!(
        tcgetpgrp(&imported(&master)).unwrap(),
        ProcessGroup::from_raw(0)
    );
    assert_eq!(
        tcsetpgrp(&imported(&master), &own).err().unwrap().errno(),
        ENOTTY
    );
}

/// The type the safe crates hand these wrappers (STYLE §5.4). `openpty` hands out
/// `CLOEXEC` descriptors, so the string-parsed route (the sanctioned source of an
/// `ImportedFd`, STYLE §5.5) rejects them and the row uses the crate's own unchecked
/// construction: the fd is open, and the row asserts the errno answer, not the flag.
fn imported(fd: &LocalFd) -> ImportedFd {
    // SAFETY: `fd` is an open descriptor from `openpty`; only `verify()`'s `CLOEXEC`
    // rule would object, and nothing in this row calls it.
    unsafe { ImportedFd::from_raw(fd.as_raw()) }
}
