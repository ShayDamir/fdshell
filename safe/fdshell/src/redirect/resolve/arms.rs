// mutants: --include-test fdshell --include-test redirect

mod source;

use super::{fd_path, table};
use crate::error::redirect::OpenRedirectError;
use crate::redirect::{OpenedTarget, Redirect, RedirectDef};
use error_stack::Report;

pub(super) use source::pair_of;
pub(super) use source::resolve_var;

/// Path source: dispatch on the open pass's entry — a flagged magic def runs
/// its own open at this point in the walk, through the fd state the preceding
/// defs leave (`redirect/resolve/fd_path.rs`; the pass decided the flag on the
/// final expanded name, `redirect/open/target.rs`, and opened nothing for it —
/// task #482). An ordinary def is adopted: clone the pass's fd above the
/// targets. `(None, None)` is the invariant arm of a `File` entry: only a magic
/// entry ever has no fd (§4.10).
pub(super) fn resolve_path(
    def: &RedirectDef,
    entry: &OpenedTarget,
    min_fd: i32,
    built: &[Redirect],
    seed: &[Redirect],
    noclobber: bool,
) -> Result<(Redirect, Option<Redirect>), Report<OpenRedirectError>> {
    let OpenedTarget::File { magic, fd } = entry else {
        return Err(Report::new(OpenRedirectError::Never));
    };
    match (magic, fd) {
        // gamma-equivalent: expr.increment on `min_fd` -> `(min_fd) + 1`; invariant: the caller passes `min_fd` as a floor already above every target; one more still clears them, so no observable fd changes; re-derive when: the reason's invariant stops holding
        // #[gamma::skip(expr.increment, reason = "the caller passes `min_fd` as a floor already above every target; one more still clears them, so no observable fd changes", tag = "equivalent")]
        (Some((prefix, n)), _) => fd_path::resolve(def, prefix, *n, min_fd, built, seed, noclobber),
        // gamma-equivalent: expr.increment on `min_fd` -> `(min_fd) + 1`; invariant: the caller passes `min_fd` as a floor already above every target; one more still clears them, so no observable fd changes; re-derive when: the reason's invariant stops holding
        // #[gamma::skip(expr.increment, reason = "the caller passes `min_fd` as a floor already above every target; one more still clears them, so no observable fd changes", tag = "equivalent")]
        (None, Some(f)) => source::adopt(def.export_to, def.extra_to, f, min_fd),
        (None, None) => Err(Report::new(OpenRedirectError::Never)),
    }
}

/// `N>&M` source: the descriptor the command's **preceding** redirections left
/// on `M` (`redirect/resolve/table.rs`), cloned above every target of the
/// command. `cmd > f 2>&1` therefore lands fd 2 on `f`'s open file description,
/// sharing its offset, exactly as bash's `dup2` of the post-redirect fd 1 does.
pub(super) fn resolve_dup(
    export_to: i32,
    min_fd: i32,
    from: i32,
    built: &[Redirect],
    seed: &[Redirect],
) -> Result<(Redirect, Option<Redirect>), Report<OpenRedirectError>> {
    let local = table::source(from, built, seed, min_fd)?;
    Ok((Redirect::new(export_to, local), None))
}

/// A `&`-operator's operand word, classified by the open pass
/// (`redirect/open/dupword.rs`): `Dup` and `Close` need no fd from the pass, a
/// `File` entry is an ordinary path def and resolves like one.
// gamma-equivalent: parameter.default_shadow on `) -> Result<(Redirect, Option<Redirect>), Report<OpenRedirectError>> {` -> ``; invariant: the floor is unit-pinned exact in redirect/tests.rs; shadowing it to the default only moves the clone above the targets, which every downstream test asserts only as a lower bound; re-derive when: the reason's invariant stops holding
// #[gamma::skip(parameter.default_shadow, reason = "the floor is unit-pinned exact in redirect/tests.rs; shadowing it to the default only moves the clone above the targets, which every downstream test asserts only as a lower bound", tag = "equivalent")]
pub(super) fn resolve_dup_word(
    def: &RedirectDef,
    entry: &OpenedTarget,
    min_fd: i32,
    built: &[Redirect],
    seed: &[Redirect],
    noclobber: bool,
) -> Result<(Redirect, Option<Redirect>), Report<OpenRedirectError>> {
    match entry {
        // gamma-equivalent: expr.increment on `min_fd` -> `(min_fd) + 1`; invariant: the caller passes `min_fd` as a floor already above every target; one more still clears them, so no observable fd changes; re-derive when: the reason's invariant stops holding
        // #[gamma::skip(expr.increment, reason = "the caller passes `min_fd` as a floor already above every target; one more still clears them, so no observable fd changes", tag = "equivalent")]
        OpenedTarget::Dup(from) => resolve_dup(def.export_to, min_fd, *from, built, seed),
        OpenedTarget::Close => Ok((
            Redirect::Close {
                export_to: def.export_to,
            },
            None,
        )),
        // gamma-equivalent: expr.increment on `min_fd` -> `(min_fd) + 1`; invariant: the caller passes `min_fd` as a floor already above every target; one more still clears them, so no observable fd changes; re-derive when: the reason's invariant stops holding
        // #[gamma::skip(expr.increment, reason = "the caller passes `min_fd` as a floor already above every target; one more still clears them, so no observable fd changes", tag = "equivalent")]
        OpenedTarget::File { .. } => resolve_path(def, entry, min_fd, built, seed, noclobber),
    }
}
