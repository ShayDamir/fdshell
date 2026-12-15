// mutants: -C --lib -C --test -C shopt -- -E 'test(/^intercept::shopt::/) | binary(shopt)'
//! The strict-base pin: `--dirfd` / `--dirfd=VALUE` and the base decision that
//! follows it (README "Strict mode").

use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use sys::LocalFd;
use sys::ShortCStr;

use crate::error::cmd::CmdError;
use crate::state::ShellState;

/// Pull `--dirfd` / `--dirfd=VALUE` out of the word list and resolve the value
/// to a frozen clone of the named directory fd. The word list is `shopt`'s
/// **expanded** fields, and the `%` arm is off for this family, so the value is
/// the fd-variable word `%name`: the `%` stripped, the bare name looked up in the
/// fd table (the `cd`/`send_fd` lookup), and the fd cloned — the clone refers to
/// the directory inode, so `cd`, a later re-bind and `unset` cannot move it.
/// Both spellings are accepted, mirroring the builtins' argparse split.
pub(super) fn extract_dirfd(
    args: &[ShortCStr],
    state: &ShellState,
) -> Result<(Vec<ShortCStr>, Option<LocalFd>), Report<CmdError>> {
    let mut rest = Vec::new();
    let mut pin = None;
    let mut i = 0;
    while let Some(arg) = args.get(i) {
        if let Some(value) = arg.strip_prefix(b"--dirfd=") {
            pin = Some(resolve_pin(&value, state)?);
        } else if arg.eq_bytes(b"--dirfd") {
            let value = args.get(i + 1).ok_or(CmdError::ShoptDirfd)?;
            pin = Some(resolve_pin(value, state)?);
            i += 1;
        } else {
            rest.push(arg.clone());
        }
        i += 1;
    }
    Ok((rest, pin))
}

/// `%name` → a frozen clone of the named directory fd. A value without `%` is
/// [`CmdError::ShoptDirfd`]; an unset name is [`CmdError::FdNotSet`].
fn resolve_pin(value: &ShortCStr, state: &ShellState) -> Result<LocalFd, Report<CmdError>> {
    let name = value.strip_prefix(b"%").ok_or(CmdError::ShoptDirfd)?;
    let fdvar = state.fds.get(&name).ok_or(CmdError::FdNotSet)?;
    fdvar.fd.try_clone().change_context(CmdError::Fd)
}

/// The base decision: a given pin pins the base; a strict-enable (`-s` naming
/// `strict`) without a pin resets it to `%CWD` — the reset rule, so after any
/// strict-enable the base is either the default or the one that command named.
/// `-u`, every other toggle and a bare query leave the stored pin alone.
pub(super) fn apply_base(state: &mut ShellState, args: &[ShortCStr], pin: Option<LocalFd>) {
    if let Some(fd) = pin {
        state.strict_dirfd = Some(fd);
    } else if args.first().is_some_and(|f| f.eq_bytes(b"-s"))
        && args.iter().skip(1).any(|n| n.eq_bytes(b"strict"))
    {
        state.strict_dirfd = None;
    }
}
