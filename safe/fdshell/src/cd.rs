// mutants: --include-test fdshell --include-test cd_expand

use error_stack::{Report, ResultExt};

use crate::envvars;
use crate::error::cd::CdError;
use crate::state::{FdVar, ShellState};
use sys::fcntl::{O_DIRECTORY, O_NOFOLLOW};
use sys::openat2::{OpenHow, RESOLVE_NO_SYMLINKS};
use sys::{AtFd, LocalFd, Origin, Position, ShortCStr, Trace};

/// The directory to move to. The caller (`intercept/cd.rs`) decides **which**
/// form a `cd` line is: it owns the raw word, the expanded fields and the
/// usage error, while `cd` only opens the target it is handed.
#[derive(Debug)]
pub(crate) enum CdTarget {
    /// `$HOME`: the bare `cd`, and every operand whose expansion produced no
    /// field at all (`cd "$@"` with an empty positional deque). `HOME` is read
    /// through [`ShellState::var_value`] — the shell's variables first, the
    /// startup `environ` snapshot as the fallback — i.e. the same lookup
    /// `$HOME` and `~` use, never the live process environment (LESSONS #282).
    Home,
    /// `OLDPWD`: the `cd -` form, which bash reads on the **expanded** field
    /// (`D=-; cd "$D"` is the old cwd even when a directory named `-` exists).
    /// The form reads the `%OLDCWD` **fd variable**, not the `OLDPWD` *variable*
    /// this task maintains ([`crate::envvars`]): editing the name does not
    /// redirect `-` (POSIX leaves that unspecified).
    OldCwd,
    /// The fdshell-only `%name` form, read on the **raw** word: `name` carries
    /// **no** `%`, the fd table's key shape. Expanding the word would hand the
    /// fd *number* to the path arm and drop the stored `Origin`.
    Var(ShortCStr),
    /// A path, opened relative to the shell's cwd.
    Path(ShortCStr),
}

pub(crate) fn cd(
    target: CdTarget,
    state: &mut ShellState,
    set_at: Position,
) -> Result<(), Report<CdError>> {
    let (new_fd, origin) = match target {
        CdTarget::Home => cd_home(state)?,
        CdTarget::OldCwd => cd_var(&c"OLDCWD".into(), state)?,
        CdTarget::Var(name) => cd_var(&name, state)?,
        CdTarget::Path(path) => cd_path(&path, state.strict())?,
    };
    let old = envvars::printed();
    new_fd.fchdir().change_context(CdError::CdPathOpen)?;
    state.move_cwd(new_fd, origin, set_at);
    envvars::refresh_pwd(state);
    envvars::refresh_oldpwd(state, old);
    Ok(())
}

/// The bare `cd`'s target: `HOME` read through [`ShellState::var_value`] — the
/// shell's own variables first, the startup `environ` snapshot as the fallback
/// — the **same lookup `$HOME` and `~` use** (`substitute/resolve.rs`,
/// `substitute/tilde.rs`), so `HOME=/tmp/H; cd` lands in `/tmp/H` (LESSONS
/// #282: one fact, one lookup, one source; `sys::env::getenv` was the live
/// process environment and could only drift). `HOME` set in neither table is
/// [`CdError::HomeNotSet`]; an **empty** `HOME` is a value, so it reaches the
/// open and fails there. The provenance stays `Origin::EnvVar(HOME)`, as
/// before: it names the `HOME` fact, and the "environment variable HOME"
/// wording of `child/explain.rs` is the known imprecision of that variant
/// (renaming it touches `unsafe/sys`, out of this file's scope). Under
/// `strict` the open rejects symlinked components, see [`open_dir`].
fn cd_home(state: &ShellState) -> Result<(LocalFd, Origin), Report<CdError>> {
    let home = state
        .var_value(&ShortCStr::from(c"HOME"))
        .ok_or(CdError::HomeNotSet)?;
    let fd = open_dir(&home, state.strict())?;
    Ok((fd, Origin::EnvVar(ShortCStr::from(c"HOME"))))
}

/// Open the fd variable `%name`. The fd table is keyed by the **bare** name
/// (the `%` is the word's syntax, `substitute/percent.rs` looks the same name
/// up), so `name` arrives without it — the caller strips the prefix off the
/// raw word ([`CdTarget::Var`]) and the `%` is never added back.
fn cd_var(name: &ShortCStr, state: &ShellState) -> Result<(LocalFd, Origin), Report<CdError>> {
    let src = state.fds.get(name).ok_or(CdError::FdNotSet)?;
    let fd = src.fd.try_clone().change_context(CdError::CdPathOpen)?;
    Ok((fd, src.trace.origin.clone()))
}

fn cd_path(path: &ShortCStr, strict: bool) -> Result<(LocalFd, Origin), Report<CdError>> {
    let fd = open_dir(path, strict)?;
    Ok((fd, Origin::File(path.clone())))
}

/// Open a directory operand, rooted at the process CWD (`AT_FDCWD`) with
/// absolute operands allowed: `cd` moves the base, so it is not re-rooted
/// at the strict resolution base. Under `strict` the open also carries
/// `RESOLVE_NO_SYMLINKS`, so a symlinked component — including one inside
/// `$HOME` — is refused with `ELOOP`; the final-component `O_NOFOLLOW`
/// applies in every mode (task #26).
fn open_dir(path: &ShortCStr, strict: bool) -> Result<LocalFd, Report<CdError>> {
    // `+` not `|`: disjoint flags, `|` would leave an unkillable `|`-`^` mutant (docs/lessons/)
    let mut how = OpenHow::new((O_DIRECTORY + O_NOFOLLOW) as u64, 0);
    if strict {
        how.resolve = RESOLVE_NO_SYMLINKS;
    }
    // The named variant carries the operand, the directory the user asked for
    // (task #758): the two other `CdPathOpen` producers — `fchdir` and the
    // `%name` fd variable — have no path in scope to name.
    sys::openat2::openat2(AtFd::cwd(), path.export(), &how)
        .change_context(CdError::CdPathOpenTarget { name: path.clone() })
}

impl ShellState {
    fn move_cwd(&mut self, new_cwd: LocalFd, origin: Origin, set_at: Position) {
        let cwd_key: ShortCStr = c"CWD".into();
        if let Some(old) = self.fds.remove(&cwd_key) {
            self.fds.insert(c"OLDCWD".into(), old);
        }
        self.fds.insert(
            cwd_key,
            FdVar {
                fd: new_cwd,
                trace: Trace::at(set_at, origin),
            },
        );
    }
}

#[cfg(test)]
mod tests;
