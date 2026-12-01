//! `<( … )` / `>( … )` — a process substitution: the region's body runs
//! asynchronously in a forked child the shell never waits for, and the region
//! expands to the **path** of the pipe end the outer command uses: bash's
//! `/dev/fd/<n>` spelling, which the magic-path rule opens, never duplicates.

// mutants: -C --lib -C --test -C procsub -- -E 'test(/^substitute::proc_subst::/) | binary(procsub)'

use alloc::vec::Vec;
use core::fmt::Write;
use error_stack::{Report, ResultExt};
use sys::fork_cell::ForkCell;
use sys::{LocalFd, ShortCStr};

use super::mask::push_expanded;
use crate::error::resolve::ResolveError;
use crate::mask::MaskBit;
use crate::state::ShellState;

/// The caller consumed the trigger byte and ate the `(`; this reads the body,
/// creates the anonymous pipe, forks the body, and renders the path. `dir` is
/// the trigger byte: on `<` the end the outer command uses is the read end, on
/// `>` the write end. `quoted` is the trigger byte's mask bit, inherited by
/// every byte of the rendered path.
pub(super) fn handle(
    peek: &mut super::mask::Counting<'_>,
    dir: u8,
    cell: &ForkCell<ShellState>,
    out: &mut ShortCStr,
    out_mask: &mut Vec<MaskBit>,
    quoted: bool,
) -> Result<(), Report<ResolveError>> {
    let body = super::paren::read_paren_expr(peek)?;
    let (rd, wr) = sys::pipe::pipe2(0).change_context(ResolveError::ProcSubstPipe)?;
    // The body is never waited for — `wc -l > >(cat)` would deadlock if it
    // were, and `cat <(sleep 1; …)` would serialize. So no pidfd is kept, and
    // the body's status is discarded (bash: `cat <(exit 7); echo $?` is `0`).
    match cell
        .fork_pidfd()
        .change_context(ResolveError::ProcSubstFork)?
    {
        (_, None) => run_body(&body, cell, rd, wr, dir),
        (_, Some(pidfd)) => {
            drop(pidfd);
            render(rd, wr, dir, cell, out, out_mask, quoted)
        }
    }
}

/// The body's child: its end of the pipe becomes its stdout (`<(`) or its stdin
/// (`>(`), and both original descriptors are closed — the body sees only its own
/// stdios (bash's `cat <(ls /dev/fd)` answer), and closing the end the body does
/// not use is what lets the reader see EOF. Runs the body on this process's own
/// copy of the state and `sys::exit`s with its status. Never returns.
fn run_body(body: &[u8], cell: &ForkCell<ShellState>, rd: LocalFd, wr: LocalFd, dir: u8) -> ! {
    // bash reseeds its subshells; this fork does too (task #651).
    crate::random::reseed_after_fork(cell);
    // The body's end of the pipe becomes its stdout (`<(`) or its stdin (`>(`):
    // the fork-window wiring of STYLE §5.6. A failed wiring means the body loses
    // that stream, and the child can do nothing about it.
    let (own, other, stdio) = if dir == b'<' {
        (wr, rd, 1)
    } else {
        (rd, wr, 0)
    };
    let _ = own.export_to(stdio);
    drop(own);
    drop(other);
    // Inner scripts run standalone: state changes die with the child, so
    // provenance here is unobservable — position/origin are nominal.
    let text = sys::ScriptText::new(
        sys::ShortCStr::from_vec(body.to_vec()).unwrap_or_default(),
        sys::Position::new(1, 1),
        sys::Origin::Shell,
    );
    let _ = crate::repl::run_script(&text, cell);
    let code = cell.borrow().map_or(0, |s| s.last_status.exit_code());
    sys::exit(code)
}

/// Render the path for the end the outer command uses (`<`: the read end, `>`:
/// the write end) and close the other. The number follows STYLE §5.11: in a
/// process the `fork()` produced it is the fork-window `dup` that survives the
/// `exec()`; in the process that owns the fd table — no fork preceded the
/// expansion, so no `dup` qualifies — it is the shell's own `CLOEXEC`
/// descriptor, which [`crate::state::procsub`] keeps until the command finishes.
fn render(
    rd: LocalFd,
    wr: LocalFd,
    dir: u8,
    cell: &ForkCell<ShellState>,
    out: &mut ShortCStr,
    out_mask: &mut Vec<MaskBit>,
    quoted: bool,
) -> Result<(), Report<ResolveError>> {
    let (keep, other) = if dir == b'<' { (rd, wr) } else { (wr, rd) };
    drop(other);
    let mut path = ShortCStr::new();
    path.push(c"/dev/fd/");
    if in_shell(cell)? {
        core::write!(&mut path, "{keep}").change_context(ResolveError::Never)?;
        let mut state = cell
            .borrow_mut()
            .change_context(ResolveError::RefNotFound)?;
        state.procsub.keep(keep);
    } else {
        let owned = keep.export().change_context(ResolveError::RefNotFound)?;
        drop(keep);
        core::write!(&mut path, "{owned}").change_context(ResolveError::Never)?;
    }
    let bytes = path.as_bytes().change_context(ResolveError::Never)?;
    push_expanded(out, out_mask, bytes, quoted)
}

/// Whether this process is the one that built the state: `shell_pid` is the
/// startup `getpid()` (`$$`, `state/ctor.rs`), so it equals `getpid()` exactly
/// in the shell, and a `fork()`ed child answers `false` (task #503).
fn in_shell(cell: &ForkCell<ShellState>) -> Result<bool, Report<ResolveError>> {
    let state = cell.borrow().change_context(ResolveError::RefNotFound)?;
    Ok(state.shell_pid == sys::env::getpid())
}

#[cfg(test)]
mod tests;
