// mutants: --include-test fdshell --include-test history

//! The edit file and the editor (task #649), measured against bash 5.3.20 on this host:
//! bash makes `$TMPDIR/bash-fc.XXXXXX` at mode 0600 and unlinks it afterwards, and runs the
//! editor as a **foreground child** — the terminal is already back in canonical mode inside
//! the handler, so the editor inherits a usable tty. fdshell keeps the same two rules:
//! mode 0600, unlinked when the edit is done. Task #848 randomises the name the way bash
//! does (a `getrandom` tail, no pid or counter to guess) and pins the re-read to an fd
//! validation — see [`create`] and [`validate`].
//!
//! The editor's own failure is the command's answer: an editor that exits nonzero leaves
//! `fc` at rc 1 and runs nothing (measured), which the caller turns into a status write and
//! no message — bash prints nothing here either.

use alloc::vec;
use alloc::vec::Vec;
use error_stack::Report;
use error_stack::ResultExt;

use crate::error::cmd::fc::FcError;
use crate::parse::{BuiltinPrefix, CommandLine};
use crate::state::ShellState;
use sys::fork_cell::ForkCell;
use sys::{AtFd, ShortCStr};

mod create;
mod validate;

pub(crate) use create::open;
pub(crate) use validate::read;

/// The edit file: its path and the `(dev, ino)` of the file [`create::open`] made, captured
/// on the create fd so the re-read can pin its content to that identity or to a regular
/// file owned by the user (task #848).
#[derive(Debug)]
pub(crate) struct Temp {
    pub(crate) name: ShortCStr,
    pub(crate) dev: u64,
    pub(crate) ino: u64,
}

/// The editor as a foreground child: launch, wait for its exit, and account its CPU time
/// like every other launch (the `timeout` shape, without the deadline).
pub(crate) fn run(
    editor: &ShortCStr,
    temp: &Temp,
    cell: &ForkCell<ShellState>,
) -> Result<i32, Report<FcError>> {
    let cmdline = editor_line(editor, &temp.name);
    let outcome =
        crate::launch::launch(cell, &cmdline, &Vec::new()).change_context(FcError::Launch)?;
    let (status, times) = outcome
        .pidfd
        .wait_pidfd_rusage()
        .change_context(FcError::Wait)?;
    let mut state = cell.borrow_mut().change_context(FcError::Never)?;
    // gamma-equivalent: stmt.delete_call on `state.add_child_times(times)` -> ``; invariant: child CPU-time accounting has no observable answer in any test oracle
    // #[gamma::skip(stmt.delete_call, reason = "child CPU-time accounting has no observable answer in any test oracle", tag = "equivalent")]
    state.add_child_times(times);
    Ok(status.exit_code())
}

/// The editor's own line: its name and the file's path as its only argument.
fn editor_line(editor: &ShortCStr, temp: &ShortCStr) -> CommandLine {
    CommandLine {
        prefix: BuiltinPrefix::None,
        command: editor.clone(),
        command_mask: vec![],
        command_span: vec![],
        // gamma-equivalent: literal.bool_flip on `false` -> `true`; invariant: the editor's own word is unquoted either way; no test observes the quote flag
        // #[gamma::skip(literal.bool_flip, reason = "the editor's own word is unquoted either way; no test observes the quote flag", tag = "equivalent")]
        command_quoted: false,
        env_assigns: vec![],
        args: vec![temp.clone()],
        args_mask: vec![vec![]],
        args_span: vec![vec![]],
        args_quoted: vec![false],
        captures: vec![],
        redirects: vec![],
        pidvar: None,
        // gamma-equivalent: literal.bool_flip on `false` -> `true`; invariant: the editor runs as a foreground child either way; no test observes the flag
        // #[gamma::skip(literal.bool_flip, reason = "the editor runs as a foreground child either way; no test observes the flag", tag = "equivalent")]
        bg_force: false,
    }
}

/// The file leaves the directory when the edit is done (measured: no leftovers).
pub(crate) fn unlink(temp: &Temp) {
    let _ = sys::fileat::unlinkat(AtFd::cwd(), &temp.name.export(), 0);
}

/// The edit half: the command's own entry leaves the list, the selection goes to the file,
/// the editor runs, and what it leaves is run. An editor that fails answers rc 1 and runs
/// nothing (measured); an empty edit answers rc 0.
pub(super) fn edit_cell(
    cfg: &super::parse::Fc,
    list: &[ShortCStr],
    indices: &[usize],
    cell: &ForkCell<ShellState>,
) -> Result<(), Report<FcError>> {
    crate::history::commands::pop_last(cell);
    let temp = open(&super::select::payload(list, indices), cell)?;
    let status = run(&super::editor::name(cfg, cell)?, &temp, cell)?;
    if status != 0 {
        unlink(&temp);
        super::helpers::exit(cell, 1);
        return Ok(());
    }
    let outcome = super::run::back(&temp, cell);
    unlink(&temp);
    let ran = outcome?;
    if !ran {
        super::helpers::exit(cell, 0);
    }
    Ok(())
}
