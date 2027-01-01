// mutants: --test-lib
//! The `%in %out [COUNT]` operand core shared by the zero-copy
//! builtins (`sendfile`, `copy_file_range`, and `splice`): the `%var`
//! strip and the decimal count, written once so a parse fix cannot
//! land in one copy only. `splice` keeps its own interleaved
//! `--flags` walk and calls these helpers; the flagless builtins take
//! the whole positional body via [`two_fd_vars`].

use core::ffi::CStr;
use error_stack::{Report, ResultExt, bail, ensure};

use crate::argparse;
use crate::error::BuiltinError;

use sys::ShortCStr;

/// Parse the flagless `%in %out [COUNT]` form: `--help`/`-h` in `refs`
/// (the substituted command line) first, then the two `%var` operands
/// and an optional decimal count, rejecting any further argument.
pub(crate) fn two_fd_vars(
    refs: &[&CStr],
    args: &[ShortCStr],
) -> Result<(ShortCStr, ShortCStr, Option<u64>), Report<BuiltinError>> {
    if argparse::wants_help(refs) {
        bail!(BuiltinError::Help);
    }

    let in_var = fd_var(
        args.first()
            .ok_or(BuiltinError::MissingArgument("in fd var"))?,
        "in fd var",
    )?;
    let out_var = fd_var(
        args.get(1)
            .ok_or(BuiltinError::MissingArgument("out fd var"))?,
        "out fd var",
    )?;
    let count = match args.get(2) {
        Some(arg) => {
            ensure!(args.get(3).is_none(), BuiltinError::InvalidArgument("arg"));
            Some(parse_count(arg)?)
        }
        None => None,
    };

    Ok((in_var, out_var, count))
}

/// Strip the leading `%` from a `%var` token, rejecting an empty name or a
/// name containing another `%` (which could name more than one variable).
pub(crate) fn fd_var(
    arg: &ShortCStr,
    what: &'static str,
) -> Result<ShortCStr, Report<BuiltinError>> {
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
pub(crate) fn parse_count(s: &ShortCStr) -> Result<u64, Report<BuiltinError>> {
    let bytes = s
        .as_bytes()
        .change_context(BuiltinError::InvalidArgument("count"))?;
    let text =
        core::str::from_utf8(bytes).change_context(BuiltinError::InvalidArgument("count"))?;
    text.parse::<u64>()
        .change_context(BuiltinError::InvalidArgument("count"))
}

#[cfg(test)]
mod tests;
