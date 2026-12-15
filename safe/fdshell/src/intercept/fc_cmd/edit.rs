// mutants: -C --lib -C --test -C history -- -E 'test(/^intercept::fc_cmd::/) | test(/^intercept::history_cmd::/) | binary(history)'

//! The edit file and the editor (task #649), measured against bash 5.3.20 on this host:
//! bash makes `$TMPDIR/bash-fc.XXXXXX` at mode 0600 and unlinks it afterwards, and runs the
//! editor as a **foreground child** — the terminal is already back in canonical mode inside
//! the handler, so the editor inherits a usable tty. fdshell names the file
//! `fdshell-fc-<pid>-<command_number>` (unique per shell, no new state field) and keeps the
//! same two rules: mode 0600, unlinked when the edit is done.
//!
//! The editor's own failure is the command's answer: an editor that exits nonzero leaves
//! `fc` at rc 1 and runs nothing (measured), which the caller turns into a status write and
//! no message — bash prints nothing here either.

use alloc::vec;
use alloc::vec::Vec;

use error_stack::{Report, ResultExt};

use crate::error::cmd::fc::FcError;
use crate::history::file;
use crate::parse::{BuiltinPrefix, CommandLine};
use crate::state::ShellState;
use sys::fcntl::{O_CREAT, O_EXCL, O_WRONLY};
use sys::fork_cell::ForkCell;
use sys::openat2::{OpenHow, openat2};
use sys::{AtFd, ShortCStr};

/// The mode bash gives the file it creates for an edit.
const MODE: u64 = 0o600;

/// The open flags of the edit file: created, exclusive, written. Summed with `+` because
/// the bits are disjoint (LESSONS: "`|` on disjoint bit flags produces equivalent mutants").
const FLAGS: i32 = O_WRONLY + O_CREAT + O_EXCL;

/// The edit file: created in `$TMPDIR` (unset answers `/tmp`), filled with `payload`,
/// closed again so the editor can open it, and named for the caller to unlink.
pub(crate) fn open(
    payload: &[u8],
    cell: &ForkCell<ShellState>,
) -> Result<ShortCStr, Report<FcError>> {
    let name = name(cell);
    let exported = name.export();
    let fd = openat2(AtFd::cwd(), &exported, &OpenHow::new(FLAGS as u64, MODE))
        .change_context(FcError::TempCreate)?;
    fd.write_all(payload).change_context(FcError::TempWrite)?;
    drop(fd);
    Ok(name)
}

/// The file's path: `$TMPDIR` (unset answers `/tmp`, as bash's `MT_USETMPDIR` does), and
/// unique per shell so two shells editing at once cannot collide.
pub(crate) fn name(cell: &ForkCell<ShellState>) -> ShortCStr {
    let Ok(state) = cell.borrow() else {
        return ShortCStr::from(c"/tmp/fdshell-fc");
    };
    let dir = state
        .var_value(&ShortCStr::from(c"TMPDIR"))
        .filter(|value| !value.is_empty())
        .cloned()
        .unwrap_or_else(|| ShortCStr::from(c"/tmp"));
    let tail = ShortCStr::from_vec(
        alloc::format!("/fdshell-fc-{}-{}", state.shell_pid, state.command_number).into_bytes(),
    )
    .unwrap_or_else(|_| ShortCStr::from(c"/"));
    ShortCStr::concat(&[&dir, &tail])
}

/// The editor as a foreground child: launch, wait for its exit, and account its CPU time
/// like every other launch (the `timeout` shape, without the deadline).
pub(crate) fn run(
    editor: &ShortCStr,
    temp: &ShortCStr,
    cell: &ForkCell<ShellState>,
) -> Result<i32, Report<FcError>> {
    let cmdline = editor_line(editor, temp);
    let outcome =
        crate::launch::launch(cell, &cmdline, &Vec::new()).change_context(FcError::Launch)?;
    let (status, times) = outcome
        .pidfd
        .wait_pidfd_rusage()
        .change_context(FcError::Wait)?;
    let mut state = cell.borrow_mut().change_context(FcError::Never)?;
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
        command_quoted: false,
        env_assigns: vec![],
        args: vec![temp.clone()],
        args_mask: vec![vec![]],
        args_span: vec![vec![]],
        args_quoted: vec![false],
        captures: vec![],
        redirects: vec![],
        pidvar: None,
        bg_force: false,
    }
}

/// The file's content, or nothing at all.
pub(crate) fn read(temp: &ShortCStr) -> Option<Vec<u8>> {
    file::read_all(&temp.export())
}

/// The file leaves the directory when the edit is done (measured: no leftovers).
pub(crate) fn unlink(temp: &ShortCStr) {
    let _ = sys::fileat::unlinkat(AtFd::cwd(), &temp.export(), 0);
}
