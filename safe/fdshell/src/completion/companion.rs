//! The synchronous socketpair client: one request, one bounded blocking
//! read of one frame, and the decoded candidates — or `[]` for any
//! syscall error, EOF, closed peer, over-cap, or malformed frame.
//!
//! The provider holds only the shell end of the socketpair. It never
//! creates a socketpair, never forks, and never resolves a path; the
//! framing lives in [`wire`], the frame read in [`io`]. LESSONS:
//! "Clearing O_NONBLOCK with F_SETFL keeps SOCK_CLOEXEC".

mod io;
pub(crate) mod launch;
pub(crate) mod lazy;
pub(crate) mod serve;
pub(crate) mod wire;

pub(crate) use launch::CompanionHandle;

use alloc::vec::Vec;

use sys::{LocalFd, ShortCStr, SyscallError};

use super::Provider;

/// Whether `argv0` names the companion (busybox-style argv0 dispatch):
/// the launcher execs the configured path with argv[0] forced to this
/// name, so setting `FDSHELL_COMPANION` to the fdshell binary itself
/// runs the reference companion.
pub fn is_companion_invocation(argv0: &ShortCStr) -> bool {
    let base = argv0.rfind_byte(b'/').map_or(0, |i| i + 1);
    argv0
        .get(base..)
        .is_some_and(|name| name.eq_bytes(b"fdshell-companion"))
}

pub(crate) struct Companion {
    fd: LocalFd,
}

impl Companion {
    pub(crate) fn new(fd: LocalFd) -> Result<Self, SyscallError> {
        fd.set_blocking()?;
        Ok(Self { fd })
    }
}

impl Provider for Companion {
    fn candidates(&self, buffer: &[u8], cursor: usize, word: &[u8]) -> Vec<Vec<u8>> {
        let Some(frame) = wire::encode_request(buffer, cursor, word) else {
            return Vec::new();
        };
        if self.fd.write_all(&frame).is_err() {
            return Vec::new();
        }
        let Some(payload) = io::read_frame(&self.fd) else {
            return Vec::new();
        };
        wire::decode_response(&payload).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests;
