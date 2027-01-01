// mutants: --include-test shortcstr
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::ffi::CStr;

mod access;
mod concat;
mod copy;
mod eq;
mod error;
mod exp;
mod float;
mod fmt;
mod format;
mod from;
mod get;
mod int;
mod len;
mod parse;
mod push;
mod push_fallback;
mod size;
mod split;
mod traits;
mod verify;

pub use error::ShortCStrError;
pub use float::FloatParse;
pub(crate) use from::from_inline;
pub use int::IntParse;
pub use int::uint::UintParse;
pub use size::InlineSize;
pub use traits::NoNul;

pub(crate) const INLINE_MAX: u8 = 30;
const INLINE_CAP: usize = INLINE_MAX as usize;

pub enum ShortCStr {
    Inline {
        len: InlineSize,
        buf: [u8; INLINE_CAP],
    },
    Static(&'static CStr, usize, usize),
    Arc {
        arc: Arc<Vec<u8>>,
        offset: usize,
        length: usize,
    },
}

/// An owned, NUL-terminated C-string view of a [`ShortCStr`].
///
/// Ensures a NUL terminator at the end of the subslice via
/// [`extend_from_slice_unchecked`], enabling zero-copy [`AsRef<CStr>`].
pub struct ExportedCStr(ShortCStr);

impl From<ShortCStr> for ExportedCStr {
    fn from(mut value: ShortCStr) -> Self {
        // SAFETY: extend_from_slice_unchecked(&[0]) seals the NUL terminator.
        // Rule 2 handles tail-slice Static as a no-op.
        unsafe { value.extend_from_slice_unchecked(&[0]) };
        ExportedCStr(value)
    }
}

impl From<&ShortCStr> for ExportedCStr {
    fn from(value: &ShortCStr) -> Self {
        value.export()
    }
}

impl ShortCStr {
    /// Seals this `ShortCStr` with a NUL terminator, producing an owned
    /// C-string suitable for passing to the kernel.
    pub fn export(&self) -> ExportedCStr {
        self.clone().into()
    }
}

impl AsRef<CStr> for ExportedCStr {
    fn as_ref(&self) -> &CStr {
        // `ExportedCStr::from` seals a NUL terminator, so `try_as_ref`
        // always succeeds for a value built through it. The fallible
        // path is `try_as_ref`/`verify`; a broken invariant is a
        // panic here, never undefined behaviour.
        match self.try_as_ref() {
            Ok(cstr) => cstr,
            Err(_) => panic!("ExportedCStr invariant violated; use try_as_ref"),
        }
    }
}

impl core::ops::Deref for ExportedCStr {
    type Target = CStr;
    fn deref(&self) -> &CStr {
        self.as_ref()
    }
}
