// mutants: --include-test importedfd
use error_stack::{Report, ResultExt};

use crate::{ImportedFd, ShortCStr, SyscallError};

impl ImportedFd {
    /// Read bytes from the fd into buf.
    pub fn read(&self, buf: &mut [u8]) -> Result<usize, SyscallError> {
        // SAFETY: `buf` is a valid mutable slice; `read` won't write past `buf.len()`.
        crate::cvt(unsafe { libc::read(self.as_raw(), buf.as_mut_ptr().cast(), buf.len()) })
            .map(|n| n as usize)
    }

    /// Write bytes to the fd.
    pub fn write(&self, buf: &[u8]) -> Result<usize, SyscallError> {
        // SAFETY: `buf` is a valid slice; `write` won't write past `buf.len()`.
        crate::cvt(unsafe { libc::write(self.as_raw(), buf.as_ptr().cast(), buf.len()) })
            .map(|n| n as usize)
    }

    /// Write all bytes, retrying on short writes and `EINTR`.
    pub fn write_all(&self, buf: &[u8]) -> Result<(), SyscallError> {
        crate::write_all::write_all_with(&mut |b| self.write(b), buf)
    }

    /// Write a ShortCStr to the fd.
    pub fn write_str(&self, s: &ShortCStr) -> Result<(), Report<SyscallError>> {
        // #[gamma::skip(try.propagate_to_unwrap, reason = "`as_bytes` fails only on a BadState ShortCStr, which no constructor produces", tag = "unreachable")]
        Ok(self.write_all(s.as_bytes().change_context(SyscallError::Never)?)?)
    }

    /// Read until EOF or buffer full.
    pub fn read_all(&self, buf: &mut [u8]) -> Result<usize, SyscallError> {
        let mut offset = 0;
        loop {
            // #[gamma::skip(try.propagate_to_unwrap, reason = "`offset` never exceeds `buf.len()` — each read is capped by the remaining slice — so `get_mut` always answers `Some`", tag = "unreachable")]
            let slice = buf.get_mut(offset..).ok_or(SyscallError::Never)?;
            match self.read(slice)? {
                0 => break,
                n => offset += n,
            }
            // #[gamma::skip(cond.always_false, reason = "a full buffer re-reads an empty slice, and `read` on an empty slice answers 0, breaking via the arm above", tag = "equivalent")]
            // #[gamma::skip(relational.ge_to_gt, reason = "`offset` never exceeds `buf.len()`, so `>` and `>=` part only at exactly full, where the empty-slice read answers 0", tag = "equivalent")]
            if offset >= buf.len() {
                // #[gamma::skip(loop.break_to_continue, reason = "continuing re-reads an empty slice, and `read` on an empty slice answers 0, breaking via the arm above", tag = "equivalent")]
                // #[gamma::skip(loop.delete_break, reason = "without the break the next read takes an empty slice and answers 0, breaking via the arm above", tag = "equivalent")]
                break;
            }
        }
        Ok(offset)
    }
}
