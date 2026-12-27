// mutants: --include-test shortcstr
use alloc::ffi::CString;
use core::ffi::CStr;
use core::num::NonZeroU8;

use crate::shortcstr::ShortCStr;

/// Types whose bytes are guaranteed to contain no NUL (zero) bytes.
///
/// Implementors must ensure all bytes returned by `as_non_zero_bytes` are non-zero.
/// The method body requires `unsafe` (for the repr-transparent cast), which is where
/// the implementor assumes responsibility for the invariant.
pub trait NoNul {
    fn as_non_zero_bytes(&self) -> &[NonZeroU8];
}

impl NoNul for CStr {
    fn as_non_zero_bytes(&self) -> &[NonZeroU8] {
        let bytes = self.to_bytes();
        // SAFETY: CStr cannot contain NUL bytes in its data range by definition.
        unsafe { core::slice::from_raw_parts(bytes.as_ptr() as *const NonZeroU8, bytes.len()) }
    }
}

// If T is NoNul, &T preserves the no-NUL invariant through deref.
impl<T: NoNul + ?Sized> NoNul for &T {
    fn as_non_zero_bytes(&self) -> &[NonZeroU8] {
        (*self).as_non_zero_bytes()
    }
}

// CString cannot contain NUL bytes in its data range by definition.
impl NoNul for CString {
    fn as_non_zero_bytes(&self) -> &[NonZeroU8] {
        let bytes = self.as_bytes();
        // SAFETY: CString cannot contain NUL bytes in its data range by definition.
        unsafe { core::slice::from_raw_parts(bytes.as_ptr() as *const NonZeroU8, bytes.len()) }
    }
}

// ShortCStr's type invariant guarantees no NUL bytes in its data range.
impl NoNul for ShortCStr {
    fn as_non_zero_bytes(&self) -> &[NonZeroU8] {
        // SAFETY: NonZeroU8 is repr(transparent) with u8.
        // ShortCStr's type invariant guarantees no NUL bytes in its data range.
        unsafe {
            let bytes = match self {
                ShortCStr::Inline { len, buf } => {
                    let n = len.as_u8() as usize;
                    // SAFETY: Inline variant always has valid length ≤ buf.len().
                    buf.get(..n).unwrap_or(&[])
                }
                ShortCStr::Static(s, offset, length) => {
                    let end = offset + length;
                    // SAFETY: Static variant always has valid offset/length within s.
                    s.to_bytes().get(*offset..end).unwrap_or(&[])
                }
                ShortCStr::Arc {
                    arc,
                    offset,
                    length,
                } => {
                    let end = offset + length;
                    // SAFETY: Arc variant always has valid offset/length within arc.
                    arc.get(*offset..end).unwrap_or(&[])
                }
            };
            core::slice::from_raw_parts(bytes.as_ptr() as *const NonZeroU8, bytes.len())
        }
    }
}
