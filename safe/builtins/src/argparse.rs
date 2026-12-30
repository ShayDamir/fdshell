// mutants: --include-test builtins --include-test parse

// Rejected as methods for this round: `split`, `next_val`, `parse_mode`,
// `parse_dirfd` (and the family's `resolve.rs`/`strict.rs` twins) parse `&CStr`
// — core's type, so an `impl CStr` here is E0116 — and the grammar is per-builtin
// argparse, not a string primitive.

use core::ffi::CStr;
use error_stack::{Report, ResultExt, bail};
use sys::{ImportedFd, ShortCStr};

use crate::error::{BuiltinError, ModeParseError};

pub fn wants_help(args: &[&CStr]) -> bool {
    args.iter()
        .any(|a| a.to_bytes() == b"--help" || a.to_bytes() == b"-h")
}

/// The `ShortCStr` twin of [`wants_help`], for the parsers that already hold
/// local words: any position answers, exactly as the `&CStr` scan does.
pub fn wants_help_short(args: &[ShortCStr]) -> bool {
    args.iter()
        .any(|a| a.eq_bytes(b"--help") || a.eq_bytes(b"-h"))
}

pub fn split(arg: &CStr) -> Result<(&[u8], Option<&CStr>), Report<BuiltinError>> {
    let bytes = arg.to_bytes_with_nul();
    if let Some(eq) = bytes.iter().position(|&c| c == b'=') {
        // `eq` is a position inside `bytes`, so both splits are in range and
        // the value suffix keeps the original trailing NUL: the only
        // fallible step left is the `CStr` rebuild, whose error arm is
        // unreachable for the same reason.
        let (key, rest) = bytes.split_at(eq);
        let (_eq, val_bytes) = rest.split_at(1);
        let Ok(val) = CStr::from_bytes_with_nul(val_bytes) else {
            bail!(BuiltinError::InvalidArgument("value"));
        };
        Ok((key, Some(val)))
    } else {
        // `bytes` came from `to_bytes_with_nul`, so the suffix is present.
        let (key, _nul) = bytes.split_at(bytes.len() - 1);
        Ok((key, None))
    }
}

pub fn next_val<'a>(
    args: &[&'a CStr],
    i: &mut usize,
    val: Option<&'a CStr>,
) -> Result<&'a CStr, Report<BuiltinError>> {
    match val {
        Some(v) => Ok(v),
        None => {
            let v = args.get(*i).ok_or(BuiltinError::InvalidArgument("arg"))?;
            *i += 1;
            Ok(v)
        }
    }
}

pub fn parse_mode(s: &CStr) -> Result<u32, Report<ModeParseError>> {
    let b = s.to_bytes();
    let (d, r) = if let Some(h) = b.strip_prefix(b"0x") {
        (h, 16)
    } else if let Some(o) = b.strip_prefix(b"0o") {
        (o, 8)
    } else {
        (b, 8)
    };
    let s = core::str::from_utf8(d).change_context(ModeParseError::Utf8)?;
    u32::from_str_radix(s, r).change_context(ModeParseError::ParseFailed)
}

pub fn parse_dirfd(s: &CStr) -> Result<Option<ImportedFd>, Report<BuiltinError>> {
    if s == c"AT_FDCWD" {
        Ok(None)
    } else {
        Ok(ImportedFd::try_from(s)
            .change_context(BuiltinError::Syscall)
            .map(Some)?)
    }
}

#[cfg(test)]
mod tests;
