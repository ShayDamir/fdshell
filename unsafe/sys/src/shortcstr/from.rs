// mutants: --include-test shortcstr

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::ffi::CStr;
use core::ops::Range;

use crate::shortcstr::{INLINE_CAP, INLINE_MAX, InlineSize, ShortCStr, ShortCStrError};

pub(crate) fn from_inline(bytes: &[u8]) -> Result<ShortCStr, ShortCStrError> {
    if bytes.len() > INLINE_MAX as usize {
        return Err(ShortCStrError::TooLarge);
    }
    let mut buf = [0u8; INLINE_CAP];
    for (dest, &src) in buf.iter_mut().zip(bytes.iter()) {
        *dest = src;
    }
    // `bytes.len() ≤ INLINE_MAX` was checked above, so this
    // cannot fail; propagate rather than assume it.
    let len = InlineSize::try_from_u8(bytes.len() as u8)?;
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

    /// Copy a non-static `CStr`'s bytes, inline when they fit and into a
    /// single `Arc` otherwise. Infallible: a `CStr`'s data range is
    /// NUL-free by definition, so unlike `from_slice` no NUL scan is
    /// needed. Complements `From<&'static CStr>`, which borrows instead.
    pub fn from_cstr(c: &CStr) -> Self {
        let bytes = c.to_bytes();
        let length = bytes.len();
        from_inline(bytes).unwrap_or_else(|_| ShortCStr::Arc {
            arc: Arc::new(bytes.to_vec()),
            offset: 0,
            length,
        })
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

    /// A view of `range` within a shared owned buffer: only the view's
    /// bytes are checked for NUL, so a NUL outside the range poisons
    /// neither this view nor its neighbours. Short views go inline and
    /// drop the `Arc`; longer views share it with the range's offset.
    pub fn from_arc_range(arc: Arc<Vec<u8>>, range: Range<usize>) -> Result<Self, ShortCStrError> {
        let Some(view) = arc.get(range.clone()) else {
            return Err(ShortCStrError::BadState);
        };
        if view.contains(&0) {
            return Err(ShortCStrError::NulByte);
        }
        let (offset, length) = (range.start, view.len());
        match from_inline(view) {
            Ok(inline) => Ok(inline),
            Err(_) => Ok(ShortCStr::Arc {
                arc,
                offset,
                length,
            }),
        }
    }

    /// [`from_arc_range`] over a buffer just wrapped in an `Arc`.
    pub fn from_vec_range(bytes: Vec<u8>, range: Range<usize>) -> Result<Self, ShortCStrError> {
        Self::from_arc_range(Arc::new(bytes), range)
    }
}

impl From<&'static CStr> for ShortCStr {
    fn from(s: &'static CStr) -> Self {
        ShortCStr::Static(s, 0, s.count_bytes())
    }
}
