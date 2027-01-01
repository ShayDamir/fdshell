// mutants: --include-test shortcstr
use core::ffi::CStr;

use crate::shortcstr::{ExportedCStr, ShortCStr, ShortCStrError};

impl ShortCStr {
    /// Check the type invariants: the view fits the backing buffer
    /// (checked arithmetic, so a hand-constructed variant cannot
    /// overflow into a false fit) and the data bytes hold no NUL.
    /// Mirrors `as_bytes()`'s bounds checks with `checked_add`.
    pub fn verify(&self) -> Result<(), ShortCStrError> {
        let bytes = match self {
            ShortCStr::Inline { len, buf } => buf
                .get(..len.as_u8() as usize)
                .ok_or(ShortCStrError::BadState)?,
            ShortCStr::Static(s, offset, length) => {
                let end = offset
                    .checked_add(*length)
                    .ok_or(ShortCStrError::BadState)?;
                if end > s.count_bytes() {
                    return Err(ShortCStrError::BadState);
                }
                s.to_bytes()
                    .get(*offset..end)
                    .ok_or(ShortCStrError::BadState)?
            }
            ShortCStr::Arc {
                arc,
                offset,
                length,
            } => {
                let end = offset
                    .checked_add(*length)
                    .ok_or(ShortCStrError::BadState)?;
                if end > arc.len() {
                    return Err(ShortCStrError::BadState);
                }
                arc.get(*offset..end).ok_or(ShortCStrError::BadState)?
            }
        };
        if bytes.contains(&0) {
            return Err(ShortCStrError::BadState);
        }
        Ok(())
    }
}

impl ExportedCStr {
    /// Check the exported invariants: the byte view is non-empty,
    /// ends in a single NUL, and holds no NUL before the last byte.
    /// The inner `ShortCStr` legitimately carries the sealing NUL,
    /// so this does not delegate to [`ShortCStr::verify`].
    pub fn verify(&self) -> Result<(), ShortCStrError> {
        let Ok(bytes) = self.0.as_cstr_bytes() else {
            return Err(ShortCStrError::BadState);
        };
        if bytes.is_empty() || !bytes.ends_with(&[0]) {
            return Err(ShortCStrError::BadState);
        }
        let data = bytes
            .get(..bytes.len() - 1)
            .ok_or(ShortCStrError::BadState)?;
        if data.contains(&0) {
            return Err(ShortCStrError::BadState);
        }
        Ok(())
    }

    /// Fallible [`AsRef::as_ref`]: verify the invariants, then build
    /// the `CStr` with the checked constructor.
    pub fn try_as_ref(&self) -> Result<&CStr, ShortCStrError> {
        self.verify()?;
        let bytes = self
            .0
            .as_cstr_bytes()
            .map_err(|_err| ShortCStrError::BadState)?;
        CStr::from_bytes_with_nul(bytes).map_err(|_err| ShortCStrError::BadState)
    }
}

#[cfg(test)]
mod tests;
