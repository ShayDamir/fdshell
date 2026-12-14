// mutants: -C --lib -C --test -C set_opts -C --test -C positional -- -E 'test(/^substitute::/) | binary(positional)'
//! The `${#…}` arm of the shell string array reads (task #532's split, to keep
//! `braced_arm.rs` under the 90-LoC cap): the element count of `[@]`/`[*]` and
//! the length of one `[idx]`, read through the same lookups the expansion uses
//! so no arm can disagree with it. The twin of `substitute/brace/length.rs`.

use error_stack::{Report, bail};
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::error::resolve::ResolveError;
use crate::state::ShellState;
use crate::substitute::borrow_state;

use super::{Shape, element_value, list, shape};

/// `${#name[@]}` (the element count) and `${#name[idx]}` (the element's length),
/// read through the same lookups so no arm can disagree with the expansion.
/// `None` is a content this module does not answer — the `#` arm's own nounset,
/// empty-name and zero readings are unchanged.
pub(crate) fn len(
    content: &ShortCStr,
    cell: &ForkCell<ShellState>,
) -> Result<Option<usize>, Report<ResolveError>> {
    let state = borrow_state(cell)?;
    let Some(shape) = shape(content) else {
        return Ok(None);
    };
    Ok(match &shape {
        Shape::All { name, .. } => {
            demand_array(&state, name, name)?;
            Some(list(name, &state).len())
        }
        // The subscript is what bash names, and a real array answers `0` for an
        // out-of-range element where the expansion arm bails (task #532).
        Shape::Element { name, subscript } => {
            demand_array(&state, name, content)?;
            Some(
                element_value(name, *subscript, &state)
                    .map(|value| value.len())
                    .unwrap_or(0),
            )
        }
    })
}

/// The `#` arm's nounset rule: it demands a **real array**, so a mere scalar
/// bails under `set -u` (`a: unbound variable` for `${#a[@]}`, `a[0]: unbound
/// variable` for `${#a[0]}`, both measured).
fn demand_array(
    state: &ShellState,
    name: &ShortCStr,
    named: &ShortCStr,
) -> Result<(), Report<ResolveError>> {
    if state.option_on(crate::options::NOUNSET) && !state.holds_str_array(name) {
        bail!(ResolveError::UnboundVariable { var: named.clone() });
    }
    Ok(())
}

#[cfg(test)]
mod tests;
