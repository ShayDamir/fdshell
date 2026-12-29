// mutants: --include-test mkdirat

use core::ffi::CStr;
use error_stack::{Report, ResultExt, bail};
use sys::ImportedFd;

use crate::error::{BuiltinError, Suggestion};

pub struct MkdiratConfig<'a> {
    pub dirfd: Option<ImportedFd>,
    pub path: &'a CStr,
    pub mode: u32,
    pub resolve: u64,
}

/// Parses mkdirat CLI arguments into an [`MkdiratConfig`].
///
/// Returns:
/// - `Err(BuiltinError::Help)` -- `--help` or `-h` was passed
/// - `Err(BuiltinError::InvalidArgument(_))` -- bad flag name, missing value, etc.
/// - `Err(BuiltinError::ModeReopenDenied)` -- the mode, as the umask leaves it,
///   denies the `openat2` that reopens the directory about to be created
pub fn mkdirat_parse<'a>(
    args: &[&'a CStr],
    strict: bool,
) -> Result<MkdiratConfig<'a>, Report<BuiltinError>> {
    if args.is_empty() || crate::argparse::wants_help(args) {
        bail!(BuiltinError::Help);
    }

    let mut dirfd = None;
    let mut mode: Option<u32> = None;
    let mut resolve: u64 = 0;
    let mut path: Option<&'a CStr> = None;
    let mut i = 0;

    while let Some(arg) = args.get(i) {
        i += 1;
        let (key, val) = crate::argparse::split(arg)?;
        match key {
            b"--dirfd" => {
                dirfd = crate::argparse::parse_dirfd(crate::argparse::next_val(args, &mut i, val)?)?
            }
            b"--mode" => {
                let s = crate::argparse::next_val(args, &mut i, val)?;
                mode = Some(
                    crate::argparse::parse_mode(s)
                        .change_context(BuiltinError::InvalidArgument("mode"))
 // gamma-equivalent: literal.str_to_empty on `"Use octal without prefix (e.g. 755) or hex with 0x prefix (e.g. 0x1ff)",` -> `""`; invariant: opaque attachment: no hook renders Suggestion text; re-derive when: the reason's invariant stops holding
// #[gamma::skip(literal.str_to_empty, reason = "opaque attachment: no hook renders Suggestion text", tag = "equivalent")]
 // gamma-equivalent: literal.str_to_xyzzy on `"Use octal without prefix (e.g. 755) or hex with 0x prefix (e.g. 0x1ff)",` -> `"xyzzy"`; invariant: opaque attachment: no hook renders Suggestion text; re-derive when: the reason's invariant stops holding
// #[gamma::skip(literal.str_to_xyzzy, reason = "opaque attachment: no hook renders Suggestion text", tag = "equivalent")]
                        .attach_opaque(Suggestion(
                            "Use octal without prefix (e.g. 755) or hex with 0x prefix (e.g. 0x1ff)",
                        ))?,
                );
            }
            b"--resolve" => {
                let s = crate::argparse::next_val(args, &mut i, val)?;
                resolve = crate::resolve::parse_resolve_flags(s)
                    .change_context(BuiltinError::InvalidArgument("resolve"))
 // gamma-equivalent: literal.str_to_empty on `"Use RESOLVE_NO_SYMLINKS, RESOLVE_NO_MAGICLINKS, RESOLVE_NO_XDEV, \` -> `""`; invariant: opaque attachment: no hook renders Suggestion text; re-derive when: the reason's invariant stops holding
// #[gamma::skip(literal.str_to_empty, reason = "opaque attachment: no hook renders Suggestion text", tag = "equivalent")]
 // gamma-equivalent: literal.str_to_xyzzy on `"Use RESOLVE_NO_SYMLINKS, RESOLVE_NO_MAGICLINKS, RESOLVE_NO_XDEV, \` -> `"xyzzy"`; invariant: opaque attachment: no hook renders Suggestion text; re-derive when: the reason's invariant stops holding
// #[gamma::skip(literal.str_to_xyzzy, reason = "opaque attachment: no hook renders Suggestion text", tag = "equivalent")]
                    .attach_opaque(Suggestion(
                        "Use RESOLVE_NO_SYMLINKS, RESOLVE_NO_MAGICLINKS, RESOLVE_NO_XDEV, \
                        RESOLVE_BENEATH, RESOLVE_IN_ROOT, RESOLVE_CACHED, or a hex value (e.g. 0x80000)",
                    ))?;
            }
            a if a.starts_with(b"-") => {
                bail!(BuiltinError::InvalidArgument("flag"));
            }
            _ => {
                if path.is_some() {
                    bail!(BuiltinError::InvalidArgument("path"));
                }
                path = Some(arg);
            }
        }
    }

    let path = path.ok_or(BuiltinError::InvalidArgument("path"))?;
    if path.to_bytes().is_empty() {
        bail!(BuiltinError::InvalidArgument("path"));
    }

    crate::strict::require_dirfd(strict, dirfd.as_ref())?;
    crate::strict::require_relative(strict, path)?;

    // Strict mode bans implicit permissions: a create must carry an explicit --mode.
    crate::strict::require_mode(strict, mode.is_some())?;

    // A mode-less invocation creates the directory with the `mkdir(1)` default;
    // the guard below rejects modes the reopen cannot survive, before mkdirat runs.
    let mode = mode.unwrap_or(crate::mode::DIR_MODE);
    crate::mode::require_reopenable(mode, crate::mode::DIR_REOPEN)
        // gamma-equivalent: literal.str_to_empty on `"Pass --mode with the owner read+execute bits (e.g. 755), or widen the umask's effect: \` -> `""`; invariant: opaque attachment: no hook renders Suggestion text; re-derive when: the reason's invariant stops holding
        // #[gamma::skip(literal.str_to_empty, reason = "opaque attachment: no hook renders Suggestion text", tag = "equivalent")]
        // gamma-equivalent: literal.str_to_xyzzy on `"Pass --mode with the owner read+execute bits (e.g. 755), or widen the umask's effect: \` -> `"xyzzy"`; invariant: opaque attachment: no hook renders Suggestion text; re-derive when: the reason's invariant stops holding
        // #[gamma::skip(literal.str_to_xyzzy, reason = "opaque attachment: no hook renders Suggestion text", tag = "equivalent")]
        .attach_opaque(Suggestion(
            "Pass --mode with the owner read+execute bits (e.g. 755), or widen the umask's effect: \
            the kernel stores the mode as `mode & ~umask` and the directory is reopened read-only",
        ))?;

    Ok(MkdiratConfig {
        dirfd,
        path,
        mode,
        resolve,
    })
}
