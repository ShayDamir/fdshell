// mutants: --test-lib
use error_stack::{Report, ResultExt};

use sys::ShortCStr;
use sys::splice::{SPLICE_F_MORE, SPLICE_F_MOVE, SPLICE_F_NONBLOCK};

use crate::error::FlagParseError;

pub(crate) fn parse_splice_flag(s: &ShortCStr) -> Result<u32, Report<FlagParseError>> {
    let b = s.as_bytes().change_context(FlagParseError::Unknown)?;
    if b.starts_with(b"0x") {
        let bytes = b.get(2..).ok_or(FlagParseError::Unknown)?;
        let h = core::str::from_utf8(bytes).change_context(FlagParseError::Utf8)?;
        u32::from_str_radix(h, 16).change_context(FlagParseError::HexParse)
    } else {
        match b {
            b"SPLICE_F_MOVE" => Ok(SPLICE_F_MOVE),
            b"SPLICE_F_NONBLOCK" => Ok(SPLICE_F_NONBLOCK),
            b"SPLICE_F_MORE" => Ok(SPLICE_F_MORE),
            _ => Err(FlagParseError::Unknown),
        }
        .change_context(FlagParseError::Unknown)
    }
}
