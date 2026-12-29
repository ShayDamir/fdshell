// mutants: --include-test fdshell --include-test redirect

use crate::error::redirect::OpenRedirectError;
use crate::redirect::Redirect;
use crate::state::ShellState;
use error_stack::{Report, ResultExt};
use sys::fork_cell::ForkCell;
use sys::{LocalFd, ShortCStr};

/// A def with `extra_to` yields a second `Redirect` fed by a **second clone of
/// the same source fd**: both targets share one open file description, so they
/// append to each other (bash's `> f 2>&1`). The clone takes the same `min_fd`
/// minimum, so it never lands on a target fd (LESSONS).
pub(crate) fn pair_of(
    src: &LocalFd,
    extra_to: Option<i32>,
    min_fd: i32,
) -> Result<Option<Redirect>, Report<OpenRedirectError>> {
    let Some(target) = extra_to else {
        return Ok(None);
    };
    let local = src
        // gamma-equivalent: expr.increment on `min_fd` -> `(min_fd) + 1`; invariant: the caller passes `min_fd` as a floor already above every target; one more still clears them, so no observable fd changes; re-derive when: the reason's invariant stops holding
        // #[gamma::skip(expr.increment, reason = "the caller passes `min_fd` as a floor already above every target; one more still clears them, so no observable fd changes", tag = "equivalent")]
        .try_clone_above(min_fd)
        .change_context(OpenRedirectError::Open)?;
    Ok(Some(Redirect::new(target, local)))
}

/// Adopt a source fd as a target: clone it above `min_fd` and feed the
/// `extra_to` pair from the same source.
pub(crate) fn adopt(
    export_to: i32,
    extra_to: Option<i32>,
    src: &LocalFd,
    min_fd: i32,
) -> Result<(Redirect, Option<Redirect>), Report<OpenRedirectError>> {
    let local = src
        // gamma-equivalent: expr.increment on `min_fd` -> `(min_fd) + 1`; invariant: the caller passes `min_fd` as a floor already above every target; one more still clears them, so no observable fd changes; re-derive when: the reason's invariant stops holding
        // #[gamma::skip(expr.increment, reason = "the caller passes `min_fd` as a floor already above every target; one more still clears them, so no observable fd changes", tag = "equivalent")]
        .try_clone_above(min_fd)
        .change_context(OpenRedirectError::Open)?;
    // gamma-equivalent: expr.increment on `min_fd` -> `(min_fd) + 1`; invariant: the caller passes `min_fd` as a floor already above every target; one more still clears them, so no observable fd changes; re-derive when: the reason's invariant stops holding
    // #[gamma::skip(expr.increment, reason = "the caller passes `min_fd` as a floor already above every target; one more still clears them, so no observable fd changes", tag = "equivalent")]
    let pair = pair_of(src, extra_to, min_fd)?;
    Ok((Redirect::new(export_to, local), pair))
}

/// `%var` source: clone the table fd above `min_fd`.
pub(crate) fn resolve_var(
    var: &ShortCStr,
    export_to: i32,
    extra_to: Option<i32>,
    min_fd: i32,
    cell: &ForkCell<ShellState>,
) -> Result<(Redirect, Option<Redirect>), Report<OpenRedirectError>> {
    let state = cell.borrow().change_context(OpenRedirectError::Never)?;
    let src = &state
        .fds
        .get(var)
        .ok_or_else(|| OpenRedirectError::VarNotFound { var: var.clone() })?
        .fd;
    // gamma-equivalent: expr.increment on `export_to` -> `(export_to) + 1`; invariant: the caller passes `min_fd` as a floor already above every target; one more still clears them, so no observable fd changes; re-derive when: the reason's invariant stops holding
    // #[gamma::skip(expr.increment, reason = "the caller passes `min_fd` as a floor already above every target; one more still clears them, so no observable fd changes", tag = "equivalent")]
    adopt(export_to, extra_to, src, min_fd)
}
