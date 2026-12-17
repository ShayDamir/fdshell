// mutants: -C --lib -C --test -C umask -C --test -C unset -C --test -C last_arg -C --test -C redirect_scope -- -E 'test(/^run_dispatch::scoped::/) | binary(umask) | binary(unset) | binary(last_arg) | binary(redirect_scope)'

//! The statement's redirect scope (POSIX #2.4): `unset`, `umask`, the
//! array-assignment statement and the `%`-namespace fd assignments are simple
//! commands, so the redirections written on them apply for the statement's
//! duration and the shell's fds come back when it finishes — the shape
//! `run_group`, `run_if` and `run_case` already use.
//!
//! The open's failure is decided by the caller's gate, not here: `unset` and
//! `umask` are in `run/failing/special.rs::SPECIAL`, so `run_dispatch.rs` feeds the result
//! through `failing::run_special` — it converts in the default mode and keeps the
//! abort scope under `set -o posix` (task #631). The status bookkeeping stays in
//! each handler, where every other builtin sets its status.
//! The array arm is not special, so its open lands in `failing::pass` at the
//! dispatch arm (task #612) — and it opens **after** its application, so a failing
//! open keeps the array. The `%`-fd assignment arm (task #709) is not special
//! either — its open lands in `failing::pass` at its own dispatch arm, in
//! `run_dispatch.rs` for the copy form and `run_dispatch/array_ops.rs` for the
//! three array forms — and it opens **first**, with the handler inside, because
//! the description's row wants the redirection to happen even when the assignment
//! itself fails. The block executors below open first too: their body runs inside
//! the scope.

use crate::error::cmd::CmdError;
use crate::redirect::{RedirectDef, Scope};
use crate::state::ShellState;
use error_stack::Report;
use sys::fork_cell::ForkCell;

/// Open the statement's scope and run `f` inside it, restoring on every exit
/// path (`Scope::run`'s rule).
pub(super) fn run<T, F>(
    redirects: &[RedirectDef],
    cell: &ForkCell<ShellState>,
    f: F,
) -> Result<T, Report<CmdError>>
where
    F: FnOnce() -> Result<T, Report<CmdError>>,
{
    Scope::open(redirects, cell)?.run(f)
}
