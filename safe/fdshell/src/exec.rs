// mutants: -C --lib -C --test -C envvars -C --test -C readme_example -- -E 'test(/^exec::/) | test(/^envvars::/) | binary(envvars) | binary(readme_example)'
mod environ;
mod search;

pub(crate) use search::resolve_std_path;
pub use search::{resolve_path, resolve_path_str};

use alloc::vec::Vec;
use core::ffi::CStr;
use hashbrown::HashMap;

use error_stack::{Report, ResultExt};
use sys::{AtFd, ExportedCStr, ImportedStr, LocalFd, ShortCStr};

use crate::envfilter::EnvFilter;
use crate::error::child_process::ChildProcessError;

use environ::get_environ;

fn prepare_envp<'a>(
    environ: &'a [(ShortCStr, ShortCStr)],
    exports: &'a HashMap<ShortCStr, Option<ImportedStr>>,
    env_filter: &EnvFilter,
    shell_sock: Option<&LocalFd>,
    cwd_fd: Option<&LocalFd>,
) -> Result<Vec<ExportedCStr>, Report<ChildProcessError>> {
    let exec_sock = shell_sock
        .map(|s| s.export())
        .transpose()
        .change_context(ChildProcessError::ExportFailed)?;
    let dirfd_name: ShortCStr = c"FDSHELL_DIRFD".into();
    let exec_dirfd = cwd_fd
        .filter(|_| env_filter.is_allowed(&dirfd_name))
        .map(|f| f.export())
        .transpose()
        .change_context(ChildProcessError::ExportFailed)?;
    Ok(get_environ(
        sys::env::getpid(),
        environ,
        exports,
        env_filter,
        exec_sock.as_ref(),
        exec_dirfd.as_ref(),
    ))
}

pub fn exec_fd(
    fd: &LocalFd,
    argv: &[&CStr],
    environ: &[(ShortCStr, ShortCStr)],
    exports: &HashMap<ShortCStr, Option<ImportedStr>>,
    env_filter: &EnvFilter,
    shell_sock: Option<&LocalFd>,
    cwd_fd: Option<&LocalFd>,
) -> Result<(), Report<ChildProcessError>> {
    let envp = prepare_envp(environ, exports, env_filter, shell_sock, cwd_fd)?;
    builtins::execfd::execfd_exec(fd, argv, &envp).change_context(ChildProcessError::ExecFailed)
}

/// `cwd_fd` is the pinned `%CWD` descriptor whose number the env form of the fd
/// hand-off names for the child (README, STYLE §5.12). The env builder needs the
/// whole set — `environ`, `exports`, `env_filter`, `shell_sock` — so one more fd
/// argument here is cheaper than a struct only this function would fill.
#[allow(clippy::too_many_arguments)]
pub fn exec_at(
    dirfd: AtFd<'_>,
    pathname: &CStr,
    argv: &[&CStr],
    environ: &[(ShortCStr, ShortCStr)],
    exports: &HashMap<ShortCStr, Option<ImportedStr>>,
    env_filter: &EnvFilter,
    shell_sock: Option<&LocalFd>,
    cwd_fd: Option<&LocalFd>,
) -> Result<(), Report<ChildProcessError>> {
    let envp = prepare_envp(environ, exports, env_filter, shell_sock, cwd_fd)?;
    builtins::execat::execat_exec(dirfd, pathname, argv, &envp)
        .change_context(ChildProcessError::ExecFailed)
}

#[cfg(test)]
mod tests;
