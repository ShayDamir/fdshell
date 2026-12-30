// mutants: --include-test execfd
use error_stack::{Report, bail};
use sys::ShortCStr;

use crate::error::BuiltinError;

pub struct ExecFdConfig<'a> {
    pub var: &'a ShortCStr,
}

/// Parses exec_fd CLI arguments into an [`ExecFdConfig`].
///
/// Arguments must be the original (unsubstituted) words, so the `%var`
/// reference is intact; everything after the var belongs to the program.
pub fn execfd_parse<'a>(args: &'a [ShortCStr]) -> Result<ExecFdConfig<'a>, Report<BuiltinError>> {
    if args.is_empty() || crate::argparse::wants_help_short(args) {
        bail!(BuiltinError::Help);
    }

    let var = args.first().ok_or(BuiltinError::InvalidArgument("var"))?;
    if var.strip_prefix(b"%").is_none_or(|name| name.is_empty()) {
        bail!(BuiltinError::InvalidArgument("var"));
    }

    Ok(ExecFdConfig { var })
}
