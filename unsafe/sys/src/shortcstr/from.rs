// mutants: -C --test -C shortcstr -- -E 'binary(shortcstr)'

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::ffi::CStr;

use crate::shortcstr::{INLINE_CAP, INLINE_MAX, InlineSize, ShortCStr, ShortCStrError};

pub(crate) fn from_inline(bytes: &[u8]) -> Result<ShortCStr, ShortCStrError> {
    if bytes.len() > INLINE_MAX as usize {
        return Err(ShortCStrError::TooLarge);
    }
    let mut buf = [0u8; INLINE_CAP];
    for (dest, &src) in buf.iter_mut().zip(bytes.iter()) {
        *dest = src;
    }
    // SAFETY: bytes.len() ≤ INLINE_MAX, checked above.
    let len = unsafe { InlineSize::from_u8(bytes.len() as u8) };
    Ok(ShortCStr::Inline { len, buf })
}

impl ShortCStr {
    pub fn from_vec(bytes: Vec<u8>) -> Result<Self, ShortCStrError> {
        if bytes.contains(&0) {
            return Err(ShortCStrError::NulByte);
        }
        let length = bytes.len();
        Ok(from_inline(&bytes).unwrap_or_else(|_| ShortCStr::Arc {
            arc: Arc::new(bytes),
            offset: 0,
            length,
        }))
    }

    pub fn from_slice(bytes: &[u8]) -> Result<Self, ShortCStrError> {
        if bytes.contains(&0) {
            return Err(ShortCStrError::NulByte);
        }
        let length = bytes.len();
        Ok(from_inline(bytes).unwrap_or_else(|_| ShortCStr::Arc {
            arc: Arc::new(bytes.to_vec()),
            offset: 0,
            length,
        }))
    }
}

impl From<&'static CStr> for ShortCStr {
    fn from(s: &'static CStr) -> Self {
        ShortCStr::Static(s, 0, s.count_bytes())
    }
}
