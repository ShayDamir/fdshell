//! `<( … )` / `>( … )` — a process substitution: the region's body runs
//! asynchronously in a forked child the shell never waits for, and the region
//! expands to the **path** of the pipe end the outer command uses: bash's
//! `/dev/fd/<n>` spelling, which the magic-path rule opens, never duplicates.

// mutants: --include-test fdshell --include-test procsub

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
// gamma-equivalent: parameter.default_shadow on `) -> Result<(), Report<ResolveError>> {` -> ``; invariant: the dispatch guard only fires the arm for an unquoted trigger byte, so `quoted` is always false here; re-derive when: the reason's invariant stops holding
// #[gamma::skip(parameter.default_shadow, reason = "the dispatch guard only fires the arm for an unquoted trigger byte, so `quoted` is always false here", tag = "equivalent")]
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
    // were, and `cat <(sleep 1; …)` would serialize. So the pidfd is kept
    // only in the shell, where the body is the shell's own child and
    // `state/procsub.rs` reaps it non-blockingly at the command boundary;
    // in a forked child the body re-parents to init on the child's `exec()`
    // and the pidfd is dropped as before. The body's status is discarded
    // (bash: `cat <(exit 7); echo $?` is `0`).
    match cell
        .fork_pidfd()
        .change_context(ResolveError::ProcSubstFork)?
    {
        (_, None) => run_body(body, cell, rd, wr, dir),
        (_, Some(pidfd)) => render(rd, wr, dir, cell, out, out_mask, quoted, pidfd),
    }
}

/// The body's child: its end of the pipe becomes its stdout (`<(`) or its stdin
/// (`>(`), and both original descriptors are closed — the body sees only its own
/// stdios (bash's `cat <(ls /dev/fd)` answer), and closing the end the body does
/// not use is what lets the reader see EOF. Runs the body on this process's own
/// copy of the state and `sys::exit`s with its status. Never returns.
fn run_body(body: Vec<u8>, cell: &ForkCell<ShellState>, rd: LocalFd, wr: LocalFd, dir: u8) -> ! {
    // bash reseeds its subshells; this fork does too (task #651). Pinned by
    // `tests/procsub.rs::a_procsub_body_reseeds_random`.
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
    // gamma-equivalent: literal.int_decrement on `1` -> `0`; invariant: the position is nominal and unobservable for an inner script; re-derive when: the reason's invariant stops holding
    // #[gamma::skip(literal.int_decrement, reason = "the position is nominal and unobservable for an inner script", tag = "equivalent")]
    // gamma-equivalent: literal.int_decrement on `1` -> `0`; invariant: the position is nominal and unobservable for an inner script; re-derive when: the reason's invariant stops holding
    // #[gamma::skip(literal.int_decrement, reason = "the position is nominal and unobservable for an inner script", tag = "equivalent")]
    // gamma-equivalent: literal.int_increment on `1` -> `2`; invariant: the position is nominal and unobservable for an inner script; re-derive when: the reason's invariant stops holding
    // #[gamma::skip(literal.int_increment, reason = "the position is nominal and unobservable for an inner script", tag = "equivalent")]
    // gamma-equivalent: literal.int_increment on `0` -> `1`; invariant: the position is nominal and unobservable for an inner script; re-derive when: the reason's invariant stops holding
    // #[gamma::skip(literal.int_increment, reason = "the position is nominal and unobservable for an inner script", tag = "equivalent")]
    let text = sys::ScriptText::new(
        sys::ShortCStr::from_vec(body).unwrap_or_default(),
        sys::Position::new(1, 1),
        sys::Origin::Shell,
    );
    let _ = crate::repl::run_script(&text, cell);
    // gamma-unreachable: literal.int_increment on `sys::Position::new(1, 1),` -> `2`; invariant: the borrow cannot fail in the forked child (`reset_after_fork` ran), so the `map_or` default is unreachable; re-derive when: the reason's invariant stops holding
    // #[gamma::skip(literal.int_increment, reason = "the borrow cannot fail in the forked child (`reset_after_fork` ran), so the `map_or` default is unreachable", tag = "unreachable")]
    let code = cell.borrow().map_or(0, |s| s.last_status.exit_code());
    sys::exit(code)
}

/// Render the path for the end the outer command uses (`<`: the read end, `>`:
/// the write end) and close the other. The number follows STYLE §5.11: in a
/// process the `fork()` produced it is the fork-window `dup` that survives the
/// `exec()`; in the process that owns the fd table — no fork preceded the
/// expansion, so no `dup` qualifies — it is the shell's own `CLOEXEC`
/// descriptor, which [`crate::state::procsub`] keeps until the command finishes.
#[allow(clippy::too_many_arguments)]
// gamma-equivalent: parameter.default_shadow on `) -> Result<(), Report<ResolveError>> {` -> ``; invariant: the dispatch guard only fires the arm for an unquoted trigger byte, so `quoted` is always false here; re-derive when: the reason's invariant stops holding
// #[gamma::skip(parameter.default_shadow, reason = "the dispatch guard only fires the arm for an unquoted trigger byte, so `quoted` is always false here", tag = "equivalent")]
fn render(
    rd: LocalFd,
    wr: LocalFd,
    dir: u8,
    cell: &ForkCell<ShellState>,
    out: &mut ShortCStr,
    out_mask: &mut Vec<MaskBit>,
    quoted: bool,
    pidfd: LocalFd,
) -> Result<(), Report<ResolveError>> {
    // gamma-equivalent: cond.always_true on `let (keep, other) = if dir == b'<' { (rd, wr) } else { (wr, rd) };` -> `true`; invariant: the magic path opens `O_RDWR`, so naming either end of the pipe delivers the same pipe; re-derive when: the reason's invariant stops holding
    // #[gamma::skip(cond.always_true, reason = "the magic path opens `O_RDWR`, so naming either end of the pipe delivers the same pipe", tag = "equivalent")]
    let (keep, other) = if dir == b'<' { (rd, wr) } else { (wr, rd) };
    drop(other);
    let mut path = ShortCStr::new();
    path.push(c"/dev/fd/");
    if in_shell(cell)? {
        core::write!(&mut path, "{keep}").change_context(ResolveError::Never)?;
        let mut state = cell
            .borrow_mut()
            .change_context(ResolveError::RefNotFound)?;
        state.procsub.keep(keep, pidfd);
    } else {
        // The body's pidfd belongs to the launch child, whose `exec()`
        // closes it and whose exit re-parents the body to init — there is
        // no zombie for the shell to collect, so drop it as before.
        drop(pidfd);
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
