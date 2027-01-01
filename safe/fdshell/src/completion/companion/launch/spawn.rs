//! The fork window: socketpair, CLOEXEC error pipe, and the child's
//! exec of the companion with the handed-over dups.

use alloc::vec::Vec;
use core::ffi::CStr;

use sys::{ExportedCStr, LocalFd, ShortCStr};

use super::super::Companion;

pub(crate) fn spawn(command: &ShortCStr, cwd: &LocalFd) -> Result<(Companion, LocalFd), ()> {
    let (shell_end, child_end) = sys::net::socketpair().map_err(|_err| ())?;
    // The CLOEXEC error pipe: the child reports a hand-off or exec
    // failure with a byte, and a successful exec closes the write end
    // (EOF). Without it the parent cannot tell a failed exec from a
    // running companion.
    let (err_rd, err_wr) = sys::pipe::pipe2(0).map_err(|_err| ())?;
    let (pid, pidfd) = sys::fork_pidfd::fork_pidfd().map_err(|_err| ())?;
    if pid.as_raw() == 0 {
        drop(shell_end);
        drop(err_rd);
        child_exec(command, child_end, cwd, err_wr);
    }
    drop(child_end);
    drop(err_wr);
    // The parent always gets a pidfd; `None` is the child path only.
    let pidfd = pidfd.ok_or(())?;
    let mut byte = [0u8; 1];
    if !matches!(err_rd.read(&mut byte), Ok(0)) {
        let _ = pidfd.wait_stop_or_exit();
        return Err(());
    }
    drop(err_rd);
    let client = Companion::new(shell_end).map_err(|_err| ())?;
    Ok((client, pidfd))
}

/// Never returns: a failed hand-off or exec writes a byte to the error
/// pipe and exits 127; a successful exec replaces the image and closes
/// the pipe's write end (CLOEXEC).
fn child_exec(command: &ShortCStr, child_end: LocalFd, cwd: &LocalFd, err_wr: LocalFd) -> ! {
    child_try(command, child_end, cwd);
    let _ = err_wr.write(&[1]);
    sys::exit(127);
}

fn child_try(command: &ShortCStr, child_end: LocalFd, cwd: &LocalFd) {
    if let Ok(program) = prepare_program(command, child_end, cwd) {
        let _ = builtins::execfd::execfd_exec(&program.program, &program.argv, &program.envp);
    }
}

/// Everything the exec needs, prepared in the child: the exported
/// hand-off, then the program opened on a CLOEXEC fd. Separated from
/// the exec itself so a missing or unexecutable command is one `Err`,
/// not a branch the parent cannot see.
fn prepare_program(
    command: &ShortCStr,
    child_end: LocalFd,
    cwd: &LocalFd,
) -> Result<ChildProgram, ()> {
    let (argv, envp) = prepare_child_fds(child_end, cwd)?;
    let program = sys::openat2::open(command.export(), sys::fcntl::O_CLOEXEC).map_err(|_err| ())?;
    Ok(ChildProgram {
        program,
        argv,
        envp,
    })
}

struct ChildProgram {
    program: LocalFd,
    argv: Vec<&'static CStr>,
    envp: Vec<ExportedCStr>,
}

#[cfg(test)]
mod tests;

/// The child side's hand-off: export dups of both ends and render their
/// numbers as env entries. The dups are non-CLOEXEC by construction, so
/// they survive the `exec`; the shell's own ends stay `LocalFd` CLOEXEC
/// and untouched.
pub(crate) fn prepare_child_fds(
    child_end: LocalFd,
    cwd: &LocalFd,
) -> Result<(Vec<&'static CStr>, Vec<ExportedCStr>), ()> {
    let sock = child_end.export().map_err(|_err| ())?;
    let dirfd = cwd.export().map_err(|_err| ())?;
    let sock_entry = sys::format!("FDSHELL_COMPANION_SOCK={sock}")
        .map(ExportedCStr::from)
        .map_err(|_err| ())?;
    let dir_entry = sys::format!("FDSHELL_COMPANION_DIRFD={dirfd}")
        .map(ExportedCStr::from)
        .map_err(|_err| ())?;
    Ok((
        alloc::vec![c"fdshell-companion"],
        alloc::vec![sock_entry, dir_entry],
    ))
}
