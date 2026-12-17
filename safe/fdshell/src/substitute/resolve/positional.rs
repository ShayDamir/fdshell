// mutants: -C --lib -C --test -C colon -C --test -C unset_expand -C --test -C positional -C --test -C arith -C --test -C quotes -- -E 'test(/^substitute::/) | binary(colon) | binary(unset_expand) | binary(positional) | binary(arith) | binary(quotes)'

//! The digit-run arm of the resolve layer (task #439 split, to keep [`super`]
//! under the 90-LoC cap): `$N` from its first digit. The index map, `$0` and the
//! nounset rule live in `positional_value`, shared with the braced path so the
//! two forms agree.

use error_stack::{Report, ResultExt};

use crate::error::resolve::ResolveError;
use crate::state::ShellState;
use crate::substitute::mask::Counting;
use sys::ShortCStr;

/// Expand `$N` from the digit run starting at `first_digit`: `limit` caps the run
/// at the trigger byte's quote region, exactly as a variable name is capped
/// (`"$1"2` is `$1` plus the literal `2`). `limit >= 1` here: the caller owns the
/// `limit == 0` reading (a region that ends at the `$` expands nothing and leaves
/// the `$` literal, `dollar::region_ends_at_dollar`), so `first_digit` is always
/// inside the region.
pub(in crate::substitute) fn resolve_positional_index(
    first_digit: u8,
    peek: &mut Counting<'_>,
    state: &ShellState,
    out: &mut ShortCStr,
    limit: usize,
) -> Result<(), Report<ResolveError>> {
    let mut num = ShortCStr::new();
    num.push_byte(first_digit)
        .change_context(ResolveError::Never)?;
    while num.len() < limit {
        let Some(&nc) = peek.peek() else { break };
        if !nc.is_ascii_digit() {
            break;
        }
        peek.next();
        num.push_byte(nc).change_context(ResolveError::Never)?;
    }
    let nounset = state.option_on(crate::options::NOUNSET);
    if let Some(value) = state.positional_value(&num, nounset)? {
        out.push(&value);
    }
    Ok(())
}
