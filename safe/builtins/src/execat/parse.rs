// mutants: --include-test execat
use error_stack::{Report, bail};
use sys::ShortCStr;

use crate::error::BuiltinError;

pub struct ExecAtConfig<'a> {
    pub var: &'a ShortCStr,
    pub pathname: &'a ShortCStr,
}

/// Parses exec_at CLI arguments into an [`ExecAtConfig`].
///
/// Arguments must be the original (unsubstituted) words, so the `%var`
/// reference and the pathname are intact; everything after the pathname
/// belongs to the program.
pub fn execat_parse<'a>(args: &'a [ShortCStr]) -> Result<ExecAtConfig<'a>, Report<BuiltinError>> {
    if args.is_empty() || crate::argparse::wants_help_short(args) {
        bail!(BuiltinError::Help);
    }

    let var = args.first().ok_or(BuiltinError::InvalidArgument("var"))?;
    if var.strip_prefix(b"%").is_none_or(|name| name.is_empty()) {
        bail!(BuiltinError::InvalidArgument("var"));
    }

    let pathname = args
        .get(1)
        .ok_or(BuiltinError::InvalidArgument("pathname"))?;
    if pathname.is_empty() {
        bail!(BuiltinError::InvalidArgument("pathname"));
    }

    Ok(ExecAtConfig { var, pathname })
}
