// mutants: -C --lib -C --test -C read -C --test -C trap -- -E 'test(/^intercept::read::tests::/) | binary(read) | binary(trap)'

//! The read behind accepted option words (task #719 split): the name list, the
//! prompt, the source resolution and the read itself, then the assignment and
//! the status. The two getopt complaints never reach here — `run_read` answers
//! them at status 2 and the script runs on.

use error_stack::{Report, ResultExt};

use crate::error::cmd::CmdError;
use crate::error::read::ReadError;
use crate::state::ShellState;
use sys::ScriptText;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use super::assign::assign_line;
use super::collect::{array_rejected, collect_targets, first_rejected, report_rejected};
use super::flags::ReadFlags;
use super::flags::SourceFd;
use super::flags::source_is_tty;
use super::io::read_line;
use super::line::LineEnd;
use super::putback::{put_back, take_pending};
use super::words::prompt_text;

/// Resolve the `-u` source, draw the prompt when the fd `read` reads from is a
/// terminal, read one line and write it out, then leave the status.
pub(crate) fn run(
    fields: &[ShortCStr],
    operands: &[ShortCStr],
    flags: &ReadFlags,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<(), Report<CmdError>> {
    let targets = collect_targets(operands)?;
    // The names the name rule judges (task #166), and where it stops: bash
    // processes them in order, prints one line for the first rejected one and
    // stops assigning there.
    let judged = judged_names(&targets, flags);
    let rejected_at = first_rejected(judged);
    let assignable = rejected_at.unwrap_or(targets.len());

    let resolved_fd: Option<sys::LocalFd> = resolve_source(&flags.source, cell)?;

    // bash draws the prompt only when the fd it is about to read from is a
    // terminal, so a resolved-fd failure (a missing var) precedes the write.
    if let Some(prompt) = prompt_text(fields, flags.prompt.as_ref())
        && source_is_tty(&flags.source, resolved_fd.as_ref())?
    {
        sys::ERR.write_all(prompt).change_context(CmdError::Read)?;
    }

    // The source's putback buffer (task #609): what an earlier read of it did not
    // consume. The drain-first reader serves it before any syscall, and whatever
    // the line leaves behind goes back for the next read on the same source.
    let mut pending = take_pending(cell, &flags.source, resolved_fd.as_ref())?;
    let (data, end) = read_line(&flags.source, resolved_fd.as_ref(), flags, &mut pending)?;
    put_back(cell, &flags.source, resolved_fd.as_ref(), pending)?;

    // The empty-line bail is per kind: a timeout leaves every target alone
    // (bash), and so does EOF for a *named* target (pinned); bash does assign its
    // REPLY target at EOF, so the no-name path falls through. Under `-a` EOF does
    // **not** leave the array alone — bash clears it, and `arr=()` exists at
    // rc 1 — so only the timeout leaves it untouched.
    let failed = matches!(end, LineEnd::Eof | LineEnd::Timeout);
    let nothing_read = data.is_empty();
    let leaves_untouched =
        matches!(end, LineEnd::Timeout) || (flags.array.is_none() && !targets.is_empty());
    // bash's assign-time lookup checks the `-a` operand after the read, and only
    // once the first name passed — its early check precedes the lookup. The check
    // runs in **both** branches: a timeout that reads nothing keeps bash's line too.
    let mut bad = array_rejected(flags.array.as_ref(), rejected_at.is_none(), cell)?;
    let exit = if failed && nothing_read && leaves_untouched {
        report_rejected(judged, cell)?;
        1
    } else {
        let origin = flags.source.origin();
        if !bad {
            bad |= assign_line(
                &targets,
                flags.array.as_ref(),
                &data,
                text,
                &origin,
                cell,
                assignable,
            )?;
        }
        report_rejected(judged, cell)?;
        i32::from(failed || rejected_at.is_some() || bad)
    };

    let mut state = cell.borrow_mut().change_context(CmdError::Read)?;
    state.set_last_exit(exit);
    Ok(())
}

/// The names the name rule judges. Without `-a` that is every name in order; with
/// it, bash's array branch returns before the name loop, so **only the first
/// name** is ever judged — a later bad name is never reported and never read
/// (measured: `read -a arr v x-y` assigns the array at rc 0 and says nothing,
/// while `read -a arr v-w` reports and assigns nothing).
fn judged_names<'a>(targets: &'a [ShortCStr], flags: &ReadFlags) -> &'a [ShortCStr] {
    match flags.array {
        Some(_) => targets.get(..1).unwrap_or(&[]),
        None => targets,
    }
}

/// The `-u` operand resolved to an owned descriptor: an fd variable's clone, so
/// the prompt gate tests the fd `read` is about to read from, not stdin.
fn resolve_source(
    source: &SourceFd,
    cell: &ForkCell<ShellState>,
) -> Result<Option<sys::LocalFd>, Report<CmdError>> {
    let SourceFd::FdVar(var) = source else {
        return Ok(None);
    };
    let state = cell.borrow().change_context(CmdError::Read)?;
    let fd = state
        .fds
        .get(var)
        .ok_or(ReadError::VarNotFound)
        .change_context(CmdError::Read)?
        .fd
        .try_clone()
        .change_context(CmdError::Read)?;
    Ok(Some(fd))
}
