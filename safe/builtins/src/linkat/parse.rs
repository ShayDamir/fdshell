// mutants: --include-test linkat
mod flags;

use core::ffi::CStr;
use error_stack::{Report, ResultExt, bail};
use sys::ImportedFd;

use crate::error::{BuiltinError, Suggestion};

pub struct LinkatConfig<'a> {
    pub olddirfd: Option<ImportedFd>,
    pub newdirfd: Option<ImportedFd>,
    pub oldpath: &'a CStr,
    pub newpath: &'a CStr,
    pub flags: i32,
}

/// Parses linkat CLI arguments into an [`LinkatConfig`].
pub fn linkat_parse<'a>(
    args: &[&'a CStr],
    strict: bool,
) -> Result<LinkatConfig<'a>, Report<BuiltinError>> {
    if args.is_empty() || crate::argparse::wants_help(args) {
        bail!(BuiltinError::Help);
    }

    let mut olddirfd = None;
    let mut newdirfd = None;
    let mut flags = 0i32;
    let mut oldpath: Option<&'a CStr> = None;
    let mut newpath: Option<&'a CStr> = None;
    let mut i = 0;

    while i < args.len() {
        let arg = args.get(i).ok_or(BuiltinError::InvalidArgument("arg"))?;
        i += 1;
        let (key, val) = crate::argparse::split(arg)?;
        match key {
            b"--olddirfd" => {
                olddirfd =
                    crate::argparse::parse_dirfd(crate::argparse::next_val(args, &mut i, val)?)?
            }
            b"--newdirfd" => {
                newdirfd =
                    crate::argparse::parse_dirfd(crate::argparse::next_val(args, &mut i, val)?)?
            }
            b"--flags" => {
                let s = crate::argparse::next_val(args, &mut i, val)?;
                flags = crate::linkat::parse::flags::parse_link_flags(s)
                    .change_context(BuiltinError::InvalidArgument("flags"))
                    .attach_opaque(Suggestion(
                        "Use AT_EMPTY_PATH, AT_SYMLINK_NOFOLLOW, or a hex value (e.g. 0x400)",
                    ))?;
            }
            a if a.starts_with(b"-") => {
                bail!(BuiltinError::InvalidArgument("flag"));
            }
            _ => match (oldpath.is_none(), newpath.is_none()) {
                (true, _) => oldpath = Some(arg),
                (_, true) => newpath = Some(arg),
                _ => bail!(BuiltinError::InvalidArgument("arg")),
            },
        }
    }

    let oldpath = oldpath.ok_or(BuiltinError::InvalidArgument("oldpath"))?;
    let newpath = newpath.ok_or(BuiltinError::InvalidArgument("newpath"))?;
    // An empty `oldpath` is allowed: with `AT_EMPTY_PATH` it names the file
    // the `olddirfd` fd refers to (the `O_TMPFILE` publish case). Only an
    // empty `newpath` is rejected.
    if newpath.to_bytes().is_empty() {
        bail!(BuiltinError::InvalidArgument("newpath"));
    }

    crate::strict::require_dirfd(strict, olddirfd.as_ref())?;
    crate::strict::require_relative(strict, oldpath)?;
    crate::strict::require_dirfd(strict, newdirfd.as_ref())?;
    crate::strict::require_relative(strict, newpath)?;

    Ok(LinkatConfig {
        olddirfd,
        newdirfd,
        oldpath,
        newpath,
        flags,
    })
}
