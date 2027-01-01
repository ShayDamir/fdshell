//! The synchronous socketpair client: one request, one bounded blocking
//! read of one frame, and the decoded candidates — or `[]` for any
//! syscall error, EOF, closed peer, over-cap, or malformed frame.
//!
//! The provider holds only the shell end of the socketpair. It never
//! creates a socketpair, never forks, and never resolves a path; the
//! framing lives in [`wire`], the frame read in [`io`]. LESSONS:
//! "Clearing O_NONBLOCK with F_SETFL keeps SOCK_CLOEXEC".

mod io;
mod wire;

use alloc::vec::Vec;

use sys::{LocalFd, SyscallError};

use super::Provider;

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
