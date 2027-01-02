// mutants: --include-test linkat
use core::ffi::CStr;
use error_stack::{Report, ResultExt};

use crate::error::FlagParseError;

pub(crate) fn parse_link_flags(s: &CStr) -> Result<i32, Report<FlagParseError>> {
    let b = s.to_bytes();
    if b.starts_with(b"0x") {
        let bytes = b.get(2..).ok_or(FlagParseError::Unknown)?;
        let h = core::str::from_utf8(bytes).change_context(FlagParseError::Utf8)?;
        i32::from_str_radix(h, 16).change_context(FlagParseError::HexParse)
    } else {
        b.split(|&c| c == b'|')
            .try_fold(0, |acc, name| {
                let v = match name {
                    b"AT_EMPTY_PATH" => sys::fcntl::AT_EMPTY_PATH,
                    b"AT_SYMLINK_NOFOLLOW" => sys::fileat::AT_SYMLINK_NOFOLLOW,
                    _ => return Err(FlagParseError::Unknown),
                };
                Ok(acc | v)
            })
            .change_context(FlagParseError::Unknown)
    }
}
