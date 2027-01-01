// mutants: --test-lib
//! `splice` argument parsing:
//! `splice %in %out [COUNT] [--flags FLAG]...`.
//!
//! Both operands are `%var` fd variables taken from `args` (the originals,
//! so the `%` is intact); `COUNT` is an optional byte count and `--flags`
//! is repeatable. `--help`/`-h` is checked in `refs`, the substituted
//! command line, exactly as in `copy_file_range`.

mod flags;

use core::ffi::CStr;
use error_stack::{Report, ResultExt, bail, ensure};

use crate::argparse;
use crate::error::{BuiltinError, Suggestion};

use sys::ShortCStr;

#[cfg_attr(test, derive(Debug))]
pub struct SpliceConfig {
    pub in_var: ShortCStr,
    pub out_var: ShortCStr,
    pub count: Option<u64>,
    pub flags: u32,
}

pub fn splice_parse(
    refs: &[&CStr],
    args: &[ShortCStr],
) -> Result<SpliceConfig, Report<BuiltinError>> {
    if argparse::wants_help(refs) {
        bail!(BuiltinError::Help);
    }

    let mut in_var = None;
    let mut out_var = None;
    let mut count = None;
    let mut flags = 0u32;
    let mut i = 0;
    while i < args.len() {
        let arg = args.get(i).ok_or(BuiltinError::InvalidArgument("arg"))?;
        i += 1;
        if arg.eq_bytes(b"--flags") {
            let value = args.get(i).ok_or(BuiltinError::InvalidArgument("arg"))?;
            i += 1;
            flags |= parse_flag_value(value)?;
        } else if let Some(rest) = arg.strip_prefix(b"--flags=") {
            flags |= parse_flag_value(&rest)?;
        } else if arg.starts_with(b"-") && !is_negative_count(arg) {
            // A `-` followed by a digit is a (negative) count, not a
            // flag, so `parse_count` rejects it as `count` below.
            bail!(BuiltinError::InvalidArgument("flag"));
        } else if in_var.is_none() {
            in_var = Some(fd_var(arg, "in fd var")?);
        } else if out_var.is_none() {
            out_var = Some(fd_var(arg, "out fd var")?);
        } else if count.is_none() {
            count = Some(parse_count(arg)?);
        } else {
            bail!(BuiltinError::InvalidArgument("arg"));
        }
    }

    Ok(SpliceConfig {
        in_var: in_var.ok_or(BuiltinError::MissingArgument("in fd var"))?,
        out_var: out_var.ok_or(BuiltinError::MissingArgument("out fd var"))?,
        count,
        flags,
    })
}

/// A `-` followed by a digit: a negative count attempt, not a flag.
fn is_negative_count(arg: &ShortCStr) -> bool {
    arg.first_byte() == Some(b'-') && arg.get_byte(1).is_some_and(|b| b.is_ascii_digit())
}

fn parse_flag_value(value: &ShortCStr) -> Result<u32, Report<BuiltinError>> {
    flags::parse_splice_flag(value)
        .change_context(BuiltinError::InvalidArgument("flags"))
        .attach_opaque(Suggestion(
            "Use SPLICE_F_MOVE, SPLICE_F_NONBLOCK, SPLICE_F_MORE, or a hex value (e.g. 0x2)",
        ))
}

/// Strip the leading `%` from a `%var` token, rejecting an empty name or a
/// name containing another `%` (which could name more than one variable).
fn fd_var(arg: &ShortCStr, what: &'static str) -> Result<ShortCStr, Report<BuiltinError>> {
    let name = arg
        .strip_prefix(b"%")
        .ok_or(BuiltinError::InvalidArgument(what))?;
    let bytes = name
        .as_bytes()
        .change_context(BuiltinError::InvalidArgument(what))?;
    ensure!(!bytes.is_empty(), BuiltinError::InvalidArgument(what));
    ensure!(!bytes.contains(&b'%'), BuiltinError::InvalidArgument(what));
    Ok(name)
}

/// A non-negative byte count, in decimal.
fn parse_count(s: &ShortCStr) -> Result<u64, Report<BuiltinError>> {
    let bytes = s
        .as_bytes()
        .change_context(BuiltinError::InvalidArgument("count"))?;
    let text =
        core::str::from_utf8(bytes).change_context(BuiltinError::InvalidArgument("count"))?;
    text.parse::<u64>()
        .change_context(BuiltinError::InvalidArgument("count"))
}
