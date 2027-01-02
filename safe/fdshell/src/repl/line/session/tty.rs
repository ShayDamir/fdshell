// mutants: --include-test fdshell --include-test repl

//! The real seams (task #643): the `LineReader` chunk, the wire, the termios
//! save/apply, `TIOCGWINSZ` and the zero-timeout `poll`. This file is the wiring —
//! every decision it takes belongs to a rule already pinned elsewhere (the two join
//! rules of task #630, the raw-mode set measured in `unsafe/sys`, the 80-column
//! fallback LESSONS: "The editor hardcodes its byte primitives because the crate has
//! no terminfo, so bash is the layout oracle (task #642)" pins), so the rules can be
//! tested in-process against scripted seams while these calls stay one per seam.
//!
//! The `TIOCGWINSZ` read answers here because it is a syscall, and its two failure
//! answers are the same layout: a fresh pty reports `0 x 0`, and a stdin that is not a
//! terminal answers `ENOTTY` (LESSONS: "A pty's termios baseline is host state, so
//! pins are deltas against a snapshot") — both are the measured 80. The termios
//! question is the one that decides whether there is a session at all, and a failure
//! there is the degrade in `canonical.rs`.

use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};

use crate::app::AppError;
use crate::completion::Provider;
use crate::completion::companion::CompanionHandle;
use crate::completion::companion::lazy::LazyCompanion;
use crate::repl::line::LineReader;
use crate::repl::line::keymap::Keymap;
use crate::repl::line::reader::shared::put_back_shared;
use crate::repl::line::session::read_line;
use crate::repl::line::session::seams::{Seams, TermiosOp};
use crate::state::ShellState;
use sys::fork_cell::ForkCell;
use sys::poll::{POLLIN, PollFd};
use sys::tcgetattr::{TCSANOW, Termios};

mod provider;

/// One prompt on a real terminal: the seams below, wired here, and the rules in the
/// parent module. The saved mode is this call's own, which is what makes it per
/// prompt — the `PS2` continuation cycle saves and restores separately.
pub(crate) fn prompt_session(
    cell: &ForkCell<ShellState>,
    reader: &mut LineReader,
    prompt: Vec<u8>,
    prompt_width: usize,
    buf: &mut Vec<u8>,
    limit: usize,
    handle: Rc<CompanionHandle>,
) -> Result<bool, Report<AppError>> {
    let mut saved = Termios::default();
    let columns = sys::tiocgwinsz::get(sys::IN.as_raw())
        .unwrap_or_default()
        .cols;
    let mut read = || reader.chunk(cell);
    let mut put_back = |tail: &[u8]| put_back_shared(cell, tail);
    let mut write = |bytes: &[u8]| sys::OUT.write_all(bytes).change_context(AppError::Read);
    let mut termios = |op: TermiosOp| apply(&mut saved, op);
    let mut poll = || poll_now();
    let mut interrupt = |decision| crate::interrupt::strike(cell, decision);
    let decision = crate::interrupt::decision(cell);
    let mode = cell.borrow().change_context(AppError::Borrow)?.keymap;
    let mut set_mode = |mode: Keymap| {
        let mut state = cell.borrow_mut().change_context(AppError::Borrow)?;
        state.keymap = mode;
        Ok(())
    };
    // The completion provider for this prompt: the engine (#942)
    // with the lazy companion as its `extra` source — the companion's
    // configured command and a clone of the pinned cwd fd snapshotted
    // now, the launch itself on the first Tab and only once (#946).
    // The borrow ends before the session's syscalls.
    let (command, cwd) = {
        let state = cell.borrow().change_context(AppError::Borrow)?;
        (
            state.companion_command(),
            state.cwd_fd().and_then(|fd| fd.try_clone().ok()),
        )
    };
    let extras: Vec<Box<dyn Provider>> =
        alloc::vec![Box::new(LazyCompanion::new(handle, command, cwd))];
    let seams = Seams {
        read: &mut read,
        put_back: &mut put_back,
        write: &mut write,
        termios: &mut termios,
        poll: &mut poll,
        interrupt: &mut interrupt,
        columns,
        history: crate::history::snapshot(cell),
        provider: provider::build(cell, extras)?,
        decision,
        mode,
        set_mode: &mut set_mode,
    };
    read_line(prompt, prompt_width, buf, limit, seams)
}

/// The termios policy: `Save` reads the mode and keeps it as the baseline, `Enter`
/// applies the editor's measured set to a **copy** of it — the baseline has to survive
/// for the restore — and `Restore` writes the baseline back. `TCSANOW` on both writes,
/// the sys crate's documented exit path: the raw mode leaves `OPOST`/`ONLCR` alone, so
/// nothing is queued that the switch could strand.
fn apply(saved: &mut Termios, op: TermiosOp) -> Result<(), Report<AppError>> {
    let mode = match op {
        TermiosOp::Save => {
            *saved = Termios::save(sys::IN.as_raw()).change_context(AppError::TerminalMode)?;
            return Ok(());
        }
        TermiosOp::Enter => {
            let mut mode = *saved;
            mode.enter_raw();
            mode
        }
        TermiosOp::Restore => *saved,
    };
    mode.apply(sys::IN.as_raw(), TCSANOW)
        .change_context(AppError::TerminalMode)
}

/// The poll policy's syscall: how many sources are ready *right now*, with the
/// comparison left to the policy that the rows pin. `pub(super)` for the rows that
/// probe the wrapper's own answer with fd 0 relocated onto a pipe (rule 31).
pub(super) fn poll_now() -> Result<usize, Report<AppError>> {
    let mut fds = [PollFd::new(sys::IN.as_raw(), POLLIN)];
    sys::poll::poll(&mut fds, 0).change_context(AppError::Read)
}
