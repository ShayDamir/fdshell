// mutants: --include-test shortcstr

use alloc::sync::Arc;

use crate::shortcstr::copy::copy_to_shortcstr;
use crate::shortcstr::{INLINE_CAP, InlineSize, NoNul, ShortCStr, ShortCStrError};

impl ShortCStr {
    pub fn push_byte(&mut self, byte: u8) -> Result<(), ShortCStrError> {
        if byte == 0 {
            return Err(ShortCStrError::NulByte);
        }
        // SAFETY: non-NUL checked above.
        unsafe { self.extend_from_slice_unchecked(&[byte]) };
        Ok(())
    }

    /// Infallible push of a type guaranteed to contain no NUL bytes.
    pub fn push<T: NoNul>(&mut self, val: T) {
        // SAFETY: T::as_non_zero_bytes() returns &[NonZeroU8], which cannot contain zero bytes.
        unsafe {
            let nz = val.as_non_zero_bytes();
            let bytes = core::slice::from_raw_parts(nz.as_ptr() as *const u8, nz.len());
            self.extend_from_slice_unchecked(bytes);
        }
    }

    /// Append bytes after checking for NUL. Used by `fmt::Write`.
    pub fn push_checked(&mut self, bytes: &[u8]) -> Result<(), ShortCStrError> {
        if bytes.contains(&0) {
            return Err(ShortCStrError::NulByte);
        }
        // SAFETY: all bytes validated as non-NUL above.
        unsafe { self.extend_from_slice_unchecked(bytes) };
        Ok(())
    }

    /// Append bytes without checking for NUL.
    ///
    /// # Safety
    ///
    /// The caller must ensure no byte is NUL, or intend to seal
    /// the NUL terminator via [`ExportedCStr`] or [`ShortCStr::export`].
    pub unsafe fn extend_from_slice_unchecked(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }

        let n = self.len();
        let additional = bytes.len();
        let new_len = n + additional;

        // 1. Inline with room — direct copy. The new length is
        // built before `buf` is touched; under the guard it cannot
        // fail, and a fall-through would be rebuilt by case 3.
        if let ShortCStr::Inline { len, buf } = self
            && new_len <= INLINE_CAP
            && let Ok(new_size) = InlineSize::try_from_u8(new_len as u8)
        {
            for (dest, &src) in buf.iter_mut().skip(n).take(additional).zip(bytes.iter()) {
                *dest = src;
            }
            *len = new_size;
            return;
        }

        // 2. Static tail slice pushing NUL — already present
        if bytes.len() == 1
            && bytes.first() == Some(&0)
            && let ShortCStr::Static(s, offset, length) = self
            && *offset + *length == s.count_bytes()
        {
            return;
        }

        // 3. Short data — copy into Inline
        if new_len <= INLINE_CAP
            && let Ok(view) = self.as_bytes()
        {
            *self = copy_to_shortcstr(view, 0, view.len(), bytes);
            return;
        }

        // 4. Arc tail view — in-place growth
        if let ShortCStr::Arc {
            arc,
            offset,
            length,
        } = self
            && *offset + *length == arc.len()
        {
            Arc::make_mut(arc).extend_from_slice(bytes);
            *length += additional;
            return;
        }

        // 5. Everything else — allocate Arc
        self.extend_from_slice_fallback(bytes);
    }
}
