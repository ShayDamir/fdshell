// mutants: -C --lib -C --test -C positional -C --test -C quotes -- -E 'test(/^substitute::/) | binary(positional) | binary(quotes)'

//! The two **name-shaped** arms of the `$` arm (task #439): `$<digit>` (one
//! digit, task #762) and `$<name>`. Both are name-shaped references, and both
//! are capped by the trigger byte's quote region — the cap is `dollar_subst`'s
//! own `region_ends_at_dollar`, run **before** this file is entered and
//! **before** the trigger byte is consumed, so a region that ends at the `$`
//! writes the literal `$` and consumes nothing. Keeping the cap in the caller is
//! what makes it cover every arm of the `$` arm; the digit arm's run is one
//! byte, so there the cap only decides whether the arm fires. The LESSONS entry
//! "`dollar_subst`'s digit arm is load-bearing" names this file's digit arm.

use crate::error::resolve::ResolveError;
use crate::state::ShellState;
use crate::substitute::mask::Counting;
use crate::substitute::{borrow_state, percent, resolve};
use error_stack::Report;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

/// `$0` is the program name and `$1`..`$9` are the positionals — **one digit**
/// each, because POSIX and bash read an unbraced positional as `$1`..`$9` and
/// nothing else: `$10` is `${1}0` and `$01` is `${0}1`, and the bytes after the
/// first digit reach the word loop as literals (task #762). The braced `${10}`
/// keeps its whole body as the index and never comes here.
///
/// `c` is the first digit, which the caller matched on: `peek.next()` consumes
/// it and hands it to [`resolve::resolve_positional_index`]. The region cap is
/// the caller's — a region that ends at the `$` never gets here, which is what
/// keeps the `$"…"` family (`$"1"` is `$1`, bash `1`; `"$"12` is `$12`, bash
/// parity) literal.
pub(super) fn positional(
    c: u8,
    peek: &mut Counting<'_>,
    cell: &ForkCell<ShellState>,
    out: &mut ShortCStr,
) -> Result<(), Report<ResolveError>> {
    peek.next();
    let state = borrow_state(cell)?;
    resolve::resolve_positional_index(c, &state, out)
}

/// A name never crosses out of its trigger byte's quote region (`"$v"bc` is the
/// parameter `v` plus the literal `bc`), so a region that ends at the `$` leaves
/// no name and the `$` is literal — the caller's cap, the same rule the `$"…"`
/// family member follows (the `$'…'` member decodes, task #156). `limit` is the region's remaining bytes, at least one.
pub(super) fn variable(
    peek: &mut Counting<'_>,
    cell: &ForkCell<ShellState>,
    out: &mut ShortCStr,
    limit: usize,
) -> Result<(), Report<ResolveError>> {
    let name_scs = percent::collect_name(peek, limit)?;
    let state = borrow_state(cell)?;
    if name_scs.eq_bytes(b"_") {
        // `$_`: the `_` variable set by the shell after each command.
        // Empty when unset, like every other parameter; `$_` is not
        // nounset-checked (accepted divergence: bash never reports `_`
        // unbound in `-c` mode, because `set -u` itself binds it).
        if let Some(val) = state.var_value(&name_scs) {
            out.push(&val);
        }
    } else {
        state.resolve_var_name(&name_scs, out)?;
    }
    Ok(())
}
