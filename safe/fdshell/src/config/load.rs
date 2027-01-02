// mutants: --include-test fdshell --include-test config

//! Reading and running the startup configuration: open the resolved path,
//! read it under the script cap, and run it as a script in this shell, the
//! same shape `source`'s file half runs. A missing file is the common case
//! and stays silent; every other failure is reported to stderr and the
//! shell prompts anyway — a prompt can never be ended by startup.

use core::fmt::Write;
use error_stack::{Report, ResultExt};
use sys::fork_cell::ForkCell;
use sys::{Origin, Position, ScriptText, ShortCStr, SyscallError};

use crate::app::AppError;
use crate::error::cmd::CmdError;
use crate::state::ShellState;

/// Load `path` and run it in the current shell, reporting any failure
/// except a missing file and continuing either way.
pub(crate) fn load(path: &ShortCStr, cell: &ForkCell<ShellState>) {
    let fd = match sys::openat2::open(path.export(), sys::fcntl::O_RDONLY) {
        Ok(fd) => fd,
        Err(SyscallError::ENOENT(_)) => return,
        Err(err) => {
            report(Report::new(err).change_context(AppError::ConfigOpen));
            return;
        }
    };
    let script = match read_text(&fd, path) {
        Ok(script) => script,
        Err(err) => {
            report(err);
            return;
        }
    };
    if let Err(err) = run_loaded(&script, cell) {
        report(err);
    }
}

/// Read `fd` under the script cap into a script whose origin names `path`.
fn read_text(fd: &sys::LocalFd, path: &ShortCStr) -> Result<ScriptText, Report<AppError>> {
    let content = crate::cli::load_script(fd, crate::cmd_subst::MAX_CAPTURED)?;
    let data = ShortCStr::from_vec(content).change_context(AppError::ScriptNul)?;
    Ok(ScriptText::new(
        data,
        Position::new(1, 1),
        Origin::File(path.clone()),
    ))
}

/// Run a loaded script one nesting level deeper, answering a control that
/// outlived its scope the way a typed line does.
fn run_loaded(script: &ScriptText, cell: &ForkCell<ShellState>) -> Result<(), Report<CmdError>> {
    crate::nest::deeper(
        cell,
        CmdError::NestingTooDeep,
        || match crate::script::run_script(script, cell)? {
            Some(control) => crate::repl::out_of_scope(control),
            None => Ok(()),
        },
    )
}

/// Print a startup failure to stderr; the shell keeps prompting.
fn report<E>(err: Report<E>)
where
    E: core::error::Error + Send + Sync + 'static,
{
    let _ = writeln!(crate::io::Stderr, "{err:?}");
}

#[cfg(test)]
mod tests;
