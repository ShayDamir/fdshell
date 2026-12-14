// mutants: -C --lib -C --test -C positional -- -E 'test(/^substitute::/) | binary(positional)'

//! The embedded arm of the shell string array reads, called from
//! `substitute/brace.rs`: the twin of `dollar/at_star.rs`.

use error_stack::{Report, bail};
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::error::resolve::ResolveError;
use crate::state::ShellState;
use crate::substitute::origin::Origin;

use super::{Shape, element_value, join, list, shape};
use crate::substitute::borrow_state;

/// `[*]` — and `[@]` whose trigger byte is unquoted — join the elements with the
/// first `IFS` byte into one span the caller splits; a quoted `[@]` pushes them
/// adjacent with a word boundary between. A single element is the store's, the
/// scalar answering index 0. `true` = the content was an array shape and is
/// written; `false` leaves it to the ordinary lookup.
pub(crate) fn braced(
    content: &ShortCStr,
    quoted: bool,
    cell: &ForkCell<ShellState>,
    out: &mut ShortCStr,
    origin: &mut Origin,
) -> Result<bool, Report<ResolveError>> {
    let Some(shape) = shape(content) else {
        return Ok(false);
    };
    let state = borrow_state(cell)?;
    let nounset = state.option_on(crate::options::NOUNSET);
    match &shape {
        Shape::All { name, star } => {
            push_elements(
                *star,
                quoted,
                &list(name, &state),
                state.ifs.first_byte(),
                out,
                origin,
            )?;
        }
        // An unresolved element is the nounset bail (bash reports the whole
        // `a[3]`, measured) or nothing at all.
        Shape::Element { name, subscript } => match element_value(name, *subscript, &state) {
            Some(value) => out.push(&value),
            None if nounset => {
                bail!(ResolveError::UnboundVariable {
                    var: content.clone()
                });
            }
            None => {}
        },
    }
    Ok(true)
}

/// Push a shape's elements the way its spelling joins them: `[*]`, and `[@]`
/// whose trigger byte is unquoted, join with the first `IFS` byte into one span
/// the caller splits; a quoted `[@]` pushes them adjacent with a word boundary
/// between. The operator arms of `op.rs` reuse it, so the two surfaces cannot
/// drift (LESSONS "`$@` has two join rules").
pub(crate) fn push_elements(
    star: bool,
    quoted: bool,
    elements: &[ShortCStr],
    sep: Option<u8>,
    out: &mut ShortCStr,
    origin: &mut Origin,
) -> Result<(), Report<ResolveError>> {
    if star || !quoted {
        out.push(&join(elements, sep)?);
    } else {
        adjacent(elements, out, origin);
    }
    Ok(())
}

/// Push every element adjacent to the text built so far, recording a quoted word
/// boundary at the start of each one after the first — `at_star::adjacent` for
/// the positionals.
pub(crate) fn adjacent(elements: &[ShortCStr], out: &mut ShortCStr, origin: &mut Origin) {
    for (j, element) in elements.iter().enumerate() {
        if j > 0 {
            origin.boundary(out.len(), true);
        }
        out.push(element);
    }
}
