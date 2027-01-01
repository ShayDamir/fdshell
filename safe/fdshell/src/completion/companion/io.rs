//! One bounded, blocking frame read: exactly the header, then exactly
//! the payload the header declares, never a byte more, never EOF and
//! never the cap as the stopping rule.

use alloc::vec;
use alloc::vec::Vec;

use sys::errno::EINTR;
use sys::{LocalFd, SyscallError};

use crate::completion::budget::MAX_FRAME_BYTES;

pub(crate) fn read_exact_with(
    read: &mut dyn FnMut(&mut [u8]) -> Result<usize, SyscallError>,
    buf: &mut [u8],
) -> bool {
    let mut rest = buf;
    while !rest.is_empty() {
        match read(rest) {
            Ok(0) => return false,
            Ok(n) if n <= rest.len() => {
                // The guard bounds `n` to `rest`, so the remainder exists.
                rest = rest.get_mut(n..).unwrap_or(&mut []);
            }
            Ok(_) => return false,
            Err(err) if err.errno() == EINTR => continue,
            Err(_) => return false,
        }
    }
    true
}

pub(crate) fn read_frame_with(
    read: &mut dyn FnMut(&mut [u8]) -> Result<usize, SyscallError>,
) -> Option<Vec<u8>> {
    let mut header = [0u8; 4];
    if !read_exact_with(read, &mut header) {
        return None;
    }
    let payload_len = u32::from_be_bytes(header) as usize;
    if payload_len + 4 > MAX_FRAME_BYTES {
        return None;
    }
    let mut payload = vec![0u8; payload_len];
    if !read_exact_with(read, &mut payload) {
        return None;
    }
    Some(payload)
}

pub(crate) fn read_frame(fd: &LocalFd) -> Option<Vec<u8>> {
    read_frame_with(&mut |buf| fd.read(buf))
}

#[cfg(test)]
mod tests;
