// mutants: --test-lib
//! `copy_file_range` argument parsing: `copy_file_range %in %out [COUNT]`.
//!
//! Both operands are `%var` fd variables taken from `args` (the originals, so
//! the `%` is intact); `COUNT` is an optional byte count. There are no flags,
//! so `--help`/`-h` (in `refs`, the substituted command line) is the only
//! special case, and any other token is rejected as a stray argument.

use core::ffi::CStr;
use error_stack::Report;

use crate::error::BuiltinError;
use crate::fd_operands::two_fd_vars;

use sys::ShortCStr;

#[cfg_attr(test, derive(Debug))]
pub struct CopyFileRangeConfig {
    pub in_var: ShortCStr,
    pub out_var: ShortCStr,
    pub count: Option<u64>,
}

pub fn copy_file_range_parse(
    refs: &[&CStr],
    args: &[ShortCStr],
) -> Result<CopyFileRangeConfig, Report<BuiltinError>> {
    let (in_var, out_var, count) = two_fd_vars(refs, args)?;
    Ok(CopyFileRangeConfig {
        in_var,
        out_var,
        count,
    })
}
