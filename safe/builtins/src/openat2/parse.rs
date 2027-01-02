// mutants: --include-test openat2

mod args;
mod flags;

use core::ffi::CStr;
use error_stack::{Report, bail};
use sys::fcntl::{O_CREAT, O_TMPFILE};
use sys::{ImportedFd, openat2::OpenHow};

use crate::error::BuiltinError;

pub struct Openat2Config<'a> {
    pub dirfd: Option<ImportedFd>,
    /// If set, the opened fd must be the same `(dev, ino)` as this reference.
    pub same_as: Option<ImportedFd>,
    pub path: &'a CStr,
    pub how: OpenHow,
}

/// Parses openat2 CLI arguments into an [`Openat2Config`].
pub fn openat2_parse<'a>(
    args: &[&'a CStr],
    strict: bool,
) -> Result<Openat2Config<'a>, Report<BuiltinError>> {
    if args.is_empty() || crate::argparse::wants_help(args) {
        bail!(BuiltinError::Help);
    }

    let mut acc = args::Acc::default();
    let mut i = 0;
    while let Some(arg) = args.get(i) {
        i += 1;
        args::parse_arg(&mut acc, args, &mut i, arg)?;
    }

    let path = acc.path.ok_or(BuiltinError::InvalidArgument("path"))?;
    if path.to_bytes().is_empty() {
        bail!(BuiltinError::InvalidArgument("path"));
    }

    crate::strict::require_dirfd(strict, acc.dirfd.as_ref())?;
    crate::strict::require_relative(strict, path)?;

    // `O_TMPFILE` counts as creating too: the kernel honours `mode` for an
    // unlinked temp file just as for `O_CREAT`, so a mode-less `O_TMPFILE`
    // open gets the same default (and the same strict-mode ban). Test the
    // whole `O_TMPFILE` value: it folds in `O_DIRECTORY`, so a bare
    // `& O_TMPFILE != 0` would fire on every directory open.
    let creating = acc.open_flags & O_CREAT != 0 || acc.open_flags & O_TMPFILE == O_TMPFILE;
    // Strict mode bans implicit permissions: a creating open must carry --mode.
    crate::strict::require_mode(strict, !creating || acc.mode_given)?;

    // Without `--mode`, only a creating open has a mode: it gets the POSIX
    // `open(2)` default (`sys::openat2::open` passes the same), which the
    // kernel masks with the umask. An explicit `--mode 0` stays 0; without a
    // creating flag the kernel ignores the mode, so it stays 0.
    let mode = if acc.mode_given || !creating {
        acc.mode
    } else {
        u64::from(crate::mode::CREATE_MODE)
    };

    Ok(Openat2Config {
        dirfd: acc.dirfd,
        same_as: acc.same_as,
        path,
        how: OpenHow {
            flags: acc.open_flags as u64,
            mode,
            resolve: acc.resolve,
        },
    })
}
