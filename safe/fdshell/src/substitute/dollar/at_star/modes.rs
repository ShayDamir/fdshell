//! The argument/word surface's arm of `at_star.rs` (task #222), split out for
//! the line budget; the pattern matrix stays with the arm that answers it.
//! The two must keep agreeing on the join rules (LESSONS: "`$@` has two join
//! rules"), so the shared helpers (`emit::adjacent`, `emit::joined`) stay shared
//! with the arms that answer the other surfaces.

// mutants: -C --lib -C --test -C colon -C --test -C unset_expand -C --test -C positional -C --test -C arith -C --test -C quotes -- -E 'test(/^substitute::/) | binary(colon) | binary(unset_expand) | binary(positional) | binary(arith) | binary(quotes)'

use error_stack::{Report, ResultExt};
use sys::ShortCStr;

use crate::error::resolve::ResolveError;
use crate::state::ShellState;
use crate::substitute::origin::Origin;
use crate::substitute::positional::positional_join;

/// A joined shape when `$*` or an unquoted `$@`, the boundary model for a quoted
/// `"$@"`. The braced `${@}`/`${*}` spellings reach this arm too
/// (`at_star::braced_arm`, task #795): bash's braced spelling equals the
/// unbraced one here, so one arm serves both and they cannot drift.
pub(super) fn args_arm(
    is_star: bool,
    quoted: bool,
    state: &ShellState,
    out: &mut ShortCStr,
    origin: &mut Origin,
) -> Result<(), Report<ResolveError>> {
    if is_star || !quoted {
        let before = out.len();
        let joined = positional_join(&state.positional, &state.ifs)?;
        out.push(&joined);
        origin.record(before, out.len());
        return Ok(());
    }
    super::adjacent(&state.positional, out, origin);
    Ok(())
}

/// The non-splitting text surfaces (task #288): bash's join for the stored
/// text — `$@` space-joins whatever the `IFS` is and however the trigger byte
/// is quoted (`IFS=:; v=x$@` → `[xa b]`, `IFS=; v="$@"` → `[a b]`), `$*`
/// joins with the first `IFS` byte and concatenates on an empty one
/// (`IFS=; v="$*"` → `[ab]`). The braced `${@}`/`${*}` spellings reach this arm
/// too (`at_star::braced_arm`, task #743): bash's braced spelling equals the
/// unbraced one here, so one arm serves both and they cannot drift. Each
/// positional after the first gets its join space **as text** — the stored value
/// needs it, and no splitter consumes the text, so no boundary is recorded
/// (task #744: `let` left this surface for the splitting pipeline, whose
/// `Join::Args` boundaries are the word list). The after-space placement keeps
/// an empty trailing positional as the space that follows it.
pub(super) fn text_arm(
    is_star: bool,
    state: &ShellState,
    out: &mut ShortCStr,
    origin: &mut Origin,
) -> Result<(), Report<ResolveError>> {
    if is_star {
        return super::joined(&state.positional, state.ifs.first_byte(), out, origin);
    }
    for (j, p) in state.positional.iter().enumerate() {
        if j > 0 {
            out.push_byte(b' ').change_context(ResolveError::NulByte)?;
        }
        let before = out.len();
        out.push(p);
        origin.record(before, out.len());
    }
    Ok(())
}
